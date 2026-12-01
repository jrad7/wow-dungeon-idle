//! Every colour, size and font the screens use (`[PRES-060]`, spec 10 §3.8). `tests/ui_fence.rs` holds
//! the rest of the crate to it. Panels are flat in these colours, and wear the client's frame textures
//! over them where a renderer reads the client (`skin.rs`, task 5.4.5). The run's HUD in the Flat theme
//! has a style of its own, the `HUD_*` tokens, and wears no client texture (issue #6). In the Native
//! theme (issue #36) it wears the client's unit frames, laid out by the `NATIVE_*` tokens: the stock
//! 1.12 sizes and colours, each with the FrameXML file it comes from.
//!
//! Tags: PRES-047, PRES-060, PRES-061, PRES-128.

use bevy::prelude::*;
use idle_content::common::{Rarity, School};
use idle_content::progression::Quality;
use idle_content::run::BoonCategory;

use super::fonts::UiFonts;

const fn rgb8(r: u8, g: u8, b: u8) -> Color {
    Color::srgb(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

const fn rgba8(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::srgba(
        r as f32 / 255.0,
        g as f32 / 255.0,
        b as f32 / 255.0,
        a as f32 / 255.0,
    )
}

// Surfaces.
pub const TRANSPARENT: Color = Color::NONE;
/// An image shown as it is.
pub const IMAGE_UNTINTED: Color = Color::WHITE;
pub const PANEL: Color = rgb8(0x1C, 0x1A, 0x17);
pub const PANEL_TITLE: Color = rgb8(0x2E, 0x28, 0x20);
pub const ROW: Color = rgb8(0x26, 0x23, 0x1F);
pub const BORDER: Color = rgb8(0x6B, 0x5B, 0x3E);
/// A [`super::containers::divider`]'s line: the border's gold, a little lighter.
pub const DIVIDER: Color = rgb8(0x8C, 0x76, 0x4E);
/// A divider's thickness.
pub const DIVIDER_WIDTH: f32 = 2.0;
pub const SLOT: Color = rgb8(0x12, 0x11, 0x0F);
pub const BACKDROP: Color = rgba8(0x00, 0x00, 0x00, 0xB0);
/// The splash's ground under its picture, and all of it where there is none (`[PRES-132]`).
pub const SPLASH_GROUND: Color = rgb8(0x00, 0x00, 0x00);
/// The veil over the main menu's picture, so the save list reads over it (`[PRES-133]`).
pub const MENU_VEIL: Color = rgba8(0x00, 0x00, 0x00, 0x90);
pub const FOCUS: Color = rgb8(0xFF, 0xD1, 0x00);

// Text.
pub const TEXT: Color = rgb8(0xEC, 0xE4, 0xD3);
pub const TEXT_DIM: Color = rgb8(0xA8, 0x9F, 0x8D);
pub const TEXT_TITLE: Color = rgb8(0xFF, 0xD1, 0x00);
pub const TEXT_DISABLED: Color = rgb8(0x6E, 0x69, 0x60);
const TEXT_SHADOW: Color = rgb8(0x00, 0x00, 0x00);

// Buttons.
pub const BUTTON: Color = rgb8(0x4A, 0x2E, 0x1B);
pub const BUTTON_HOVER: Color = rgb8(0x66, 0x41, 0x27);
pub const BUTTON_PRESSED: Color = rgb8(0x33, 0x1F, 0x12);
pub const BUTTON_DISABLED: Color = rgb8(0x2A, 0x28, 0x25);
pub const TAB_SELECTED: Color = rgb8(0x7D, 0x56, 0x1F);

// Toasts.
pub const TOAST_INFO: Color = rgb8(0x24, 0x33, 0x40);
pub const TOAST_WARNING: Color = rgb8(0x5A, 0x24, 0x1C);

// Bars.
pub const BAR_TRACK: Color = rgb8(0x0E, 0x0D, 0x0C);
pub const BAR_HEALTH: Color = rgb8(0x1F, 0x9E, 0x2E);
pub const BAR_MANA: Color = rgb8(0x2F, 0x5F, 0xD6);
pub const BAR_RAGE: Color = rgb8(0xC0, 0x28, 0x28);
pub const BAR_ENERGY: Color = rgb8(0xC9, 0xA6, 0x12);
pub const BAR_CAST: Color = rgb8(0xE0, 0x9A, 0x1F);
pub const BAR_XP: Color = rgb8(0x8A, 0x3F, 0xC4);

// Aura kinds (tooltips), and an aura icon's sweep.
pub const AURA_BUFF: Color = rgb8(0x3F, 0x8F, 0x3F);
pub const AURA_DEBUFF: Color = rgb8(0xB0, 0x30, 0x28);
/// The part of an aura's icon whose time has gone.
pub const AURA_SWEEP: Color = rgba8(0x00, 0x00, 0x00, 0xA0);

// The run's HUD (issue #6, design A "Clean", `[PRES-047]`): flat frames with a 1 px black edge, smooth
// bars, outlined text, the same on every renderer. It wears none of the client's frame textures.
/// A HUD frame's ground: near black, a little see-through.
pub const HUD_GROUND: Color = rgba8(0x10, 0x10, 0x10, 0xE6);
/// What [`hud_backdrop`] mixes a bar's colour into: the ground, opaque.
const HUD_GROUND_SOLID: Color = rgb8(0x10, 0x10, 0x10);
/// A HUD frame's edge, and the lines between its bars.
pub const HUD_EDGE: Color = rgb8(0x00, 0x00, 0x00);
/// An enemy's health.
pub const HUD_HOSTILE: Color = rgb8(0xC7, 0x26, 0x26);
/// Text on the HUD: white, and dim for a level or a tab not chosen.
pub const HUD_TEXT: Color = rgb8(0xFF, 0xFF, 0xFF);
pub const HUD_TEXT_DIM: Color = rgb8(0xA0, 0xA0, 0xA0);
/// A floating unit name (`[PRES-127]`): the 1.12 client's friendly-player blue for a hero, its hostile red for
/// an enemy. First guesses, for the owner to judge on the real client.
pub const NAME_HERO: Color = rgb8(0x40, 0x8C, 0xFF);
pub const NAME_ENEMY: Color = rgb8(0xFF, 0x1F, 0x1F);
/// A dead or fled unit's bar and text.
pub const HUD_GONE: Color = rgb8(0x5A, 0x5A, 0x5A);
/// How much of a colour's sRGB brightness a HUD bar's flat fill keeps (see [`hud_fill`]; issue #6
/// round 3 took it from 0.7 to 0.55).
const HUD_FILL_DEPTH: f32 = 0.55;
/// How much of a bar's own colour its empty part keeps, over the ground.
const HUD_BACKDROP_MIX: f32 = 0.2;
/// An aura icon's edge: a debuff's red, a buff's black.
pub const HUD_AURA_DEBUFF_EDGE: Color = rgb8(0xCC, 0x1A, 0x1A);
pub const HUD_AURA_BUFF_EDGE: Color = rgb8(0x00, 0x00, 0x00);
/// The meter/log panel's chosen tab's underline.
pub const HUD_TAB_UNDERLINE: Color = rgb8(0xFF, 0xD1, 0x00);

// The Native HUD's colours (issue #36, `[PRES-128]`), the 1.12 client's own.
/// A unit's health: `HealthBar.lua` and `UnitFrame.lua` start every health bar at (0, 1, 0).
pub const NATIVE_HEALTH: Color = rgb8(0x00, 0xFF, 0x00);
/// The power bars: `UnitFrame.lua`'s `ManaBarColor` 0 (mana), 1 (rage), 3 (energy).
pub const NATIVE_MANA: Color = rgb8(0x00, 0x00, 0xFF);
pub const NATIVE_RAGE: Color = rgb8(0xFF, 0x00, 0x00);
pub const NATIVE_ENERGY: Color = rgb8(0xFF, 0xFF, 0x00);
/// The casting bar's fill: `CastingBarFrame.xml`'s `BarColor r="1.0" g="0.7" b="0.0"`.
pub const NATIVE_CAST: Color = rgb8(0xFF, 0xB2, 0x00);
/// Behind the casting bar, and behind a target frame's bars: `Color r="0" g="0" b="0" a="0.5"`.
pub const NATIVE_BACKING: Color = rgba8(0x00, 0x00, 0x00, 0x80);
/// A debuff's frame: `BuffFrame.lua`'s `DebuffTypeColor["none"]`, (0.8, 0, 0). Auras carry no
/// dispel type, so every debuff takes it.
pub const NATIVE_DEBUFF: Color = rgb8(0xCC, 0x00, 0x00);
/// An enemy's name band: `TargetFrame.lua`'s `UnitReactionColor[2]`, hostile, (1, 0, 0).
pub const NATIVE_HOSTILE: Color = rgb8(0xFF, 0x00, 0x00);
/// A frame's name and a target's level: `GameFontNormalSmall`'s gold, (1, 0.82, 0).
pub const NATIVE_NAME: Color = rgb8(0xFF, 0xD1, 0x00);
/// A bar's `cur / max` and the cast's spell name: `GameFontHighlight`'s white.
pub const NATIVE_TEXT: Color = rgb8(0xFF, 0xFF, 0xFF);

// The Native run panel as the client's chat frame (issue #37, `[PRES-129]`).
/// The chat frame's ground: `FloatingChatFrame.lua`'s `DEFAULT_CHATFRAME_COLOR` (0, 0, 0) at
/// `DEFAULT_CHATFRAME_ALPHA` 0.25, the tint `FCF_SetWindowColor` and `FCF_SetWindowAlpha` give
/// `ChatFrameBackground`.
pub const NATIVE_CHAT_GROUND: Color = Color::srgba(0.0, 0.0, 0.0, 0.25);
/// The chat text: `Fonts.xml`'s `ChatFontNormal`, white.
pub const NATIVE_CHAT_TEXT: Color = rgb8(0xFF, 0xFF, 0xFF);
/// A chat tab's label: `ChatTabTemplate`'s `NormalFont`, `GameFontNormalSmall`'s gold.
pub const NATIVE_CHAT_TAB_TEXT: Color = rgb8(0xFF, 0xD1, 0x00);
/// How opaque an unchosen chat tab is: `FCF_DockUpdate` sets the chosen tab's alpha to 1.0 and the
/// others' to 0.5.
pub const NATIVE_CHAT_TAB_DIM: f32 = 0.5;

// The client's frame textures (`skin.rs`, task 5.4.5), where a renderer reads them. The flat colours
// above are what a frame shows without them.
/// Inside a dialog border: `UI-DialogBox-Background` is black at 60 %, but at that the hero
/// creation panel's dim labels were lost against the sky on the RTX 4080, so 82 % here.
pub const SKIN_DIALOG_FILL: Color = rgba8(0x00, 0x00, 0x00, 0xD0);
/// Inside a tooltip border: `UI-Tooltip-Background` (grey 138 at 73 %) under the client's
/// `TOOLTIP_DEFAULT_BACKGROUND_COLOR` (0.09, 0.09, 0.19).
pub const SKIN_TOOLTIP_FILL: Color = rgba8(0x0C, 0x0C, 0x1A, 0xBB);
/// Inside the hover window's tooltip border: the client's colour, opaque, so its lines read over
/// the scene (issue #9). Cards keep [`SKIN_TOOLTIP_FILL`].
pub const SKIN_TIP_FILL: Color = rgba8(0x0C, 0x0C, 0x1A, 0xFF);
/// A client button's face, a little under full so the pointer's can brighten it.
pub const SKIN_FACE: Color = rgb8(0xD0, 0xD0, 0xD0);
pub const SKIN_FACE_HOVER: Color = Color::WHITE;
/// A client picture button as the client draws it, untinted: the roll buttons (issue #12).
pub const SKIN_PICTURE: Color = rgb8(0xFF, 0xFF, 0xFF);
/// A client picture button that cannot be pressed: the roll buttons' up face, greyed (issue #12).
pub const SKIN_FACE_DISABLED: Color = rgb8(0x5A, 0x5A, 0x5A);
/// The flat roll button's edge when it is the picked answer; the client shows its down face instead.
pub const ROLL_PICKED: Color = rgb8(0xFF, 0xD1, 0x00);
/// The flat cancel box (issue #20): a red square with a gold X, darker while pressed, lighter under
/// the pointer.
pub const CANCEL_RED: Color = rgb8(0x8C, 0x14, 0x10);
pub const CANCEL_RED_HOVER: Color = rgb8(0xB0, 0x1E, 0x18);
pub const CANCEL_RED_PRESSED: Color = rgb8(0x5A, 0x0C, 0x0A);
/// A cancel box's side: as tall as an [`ICON_SMALL`] icon button, its padding and edge included.
pub const CANCEL_BOX: f32 = ICON_SMALL + 2.0 * SPACE_S + 2.0 * BORDER_WIDTH;
/// The cancel icon at a roster row's far right, which dismisses its hero (issue #23): small beside
/// the row's [`ROSTER_ICON`] pictures.
pub const ROW_CANCEL: f32 = 18.0;

// The client pieces of issue #21 (`[PRES-060]`).
/// The divider's height: its client bar at 100 % (`UI-DialogBox-Divider`'s 16 rows). The flat line,
/// [`DIVIDER_WIDTH`] thick, sits in its middle, so the layout is the same either way.
pub const DIVIDER_ART_HEIGHT: f32 = 16.0;
/// The gold that marks a picked row, flat: the client's `GameFontNormal` gold.
pub const PARTY_GOLD: Color = rgb8(0xFF, 0xD1, 0x00);
/// The flat gold edge's width.
pub const GOLD_EDGE_WIDTH: f32 = 2.0;
/// The client's gold border's cell on screen: half its file's 32, so its rim is about 6 wide.
pub const GOLD_EDGE_SKIN: f32 = 12.0;
/// The slot frame's rim as a share of its side: 4 of `UI-Quickslot2`'s 39 (`skin::SLOT_RIM`). The
/// picture inside is inset this far on each side.
pub const SLOT_FRAME_PAD: f32 = 4.0 / 39.0;
/// An edit button's side: the client's note button is 16, drawn a little larger to be pressed.
pub const EDIT_BUTTON: f32 = 20.0;

// The item slot (issue #26, `ui::item_slot`, `[PRES-125]`).
/// An item slot's side where a screen does not size it: the client's item button is 37.
pub const ITEM_SLOT: f32 = 37.0;
/// The flat wash over an item slot under the pointer, where the client's highlight is not in.
pub const ITEM_SLOT_HOVER: Color = rgba8(0xFF, 0xFF, 0xFF, 0x30);
/// The flat edge round the picked item slot, and its width.
pub const ITEM_SLOT_PICKED: Color = rgb8(0xFF, 0xD1, 0x00);
pub const ITEM_SLOT_PICKED_EDGE: f32 = 2.0;
/// The edge in the item's quality colour round an item slot (issue #27 D6 (a)), as a share of the
/// slot's side: about 2 px at [`ITEM_SLOT`], never under 1 px.
pub const ITEM_SLOT_QUALITY_EDGE: f32 = 2.0 / ITEM_SLOT;

/// Whether an item of `quality` wears the quality edge on its slot (issue #27 D6 (a)): Uncommon, Rare
/// and Epic do; Poor and Common keep the plain frame, as the client's later item borders do.
pub fn quality_edged(quality: Quality) -> bool {
    matches!(quality, Quality::Uncommon | Quality::Rare | Quality::Epic)
}
/// The upgrade arrow over an item slot's top-right corner, as a share of the slot's side.
pub const UPGRADE_ARROW_SHARE: f32 = 0.5;
/// The upgrade arrow, drawn by the app at startup (owner's D4 (a): 1.12.1 has no upgrade arrow and
/// no free-standing gold one): the client's uncommon-item green, a dark edge so it reads over any
/// icon, and a soft glow of the same green fading out round it.
pub const UPGRADE_ARROW: Color = rgb8(0x1E, 0xFF, 0x00);
pub const UPGRADE_ARROW_EDGE: Color = rgb8(0x06, 0x3A, 0x00);
pub const UPGRADE_GLOW: Color = rgba8(0x1E, 0xFF, 0x00, 0xB0);
/// The arrow image's side in texels, and how far its glow reaches past the arrow, in texels.
pub const UPGRADE_ARROW_TEXELS: u32 = 32;
pub const UPGRADE_GLOW_REACH: f32 = 5.0;
/// The dark edge's width round the arrow, in texels.
pub const UPGRADE_EDGE_TEXELS: f32 = 1.5;

// The hub's WoW pieces (issue #19, `[PRES-060]`, `[PRES-120]`).
/// A window's flat fill, under the client's `UI-DialogBox-Background` where it is in.
pub const WINDOW: Color = rgb8(0x1C, 0x1A, 0x17);
/// The solid backing under an opaque window's client fill (issue #27): the client's dialog fill is
/// black at about 60 %, so over black it reads as the client's dialog, with nothing showing through.
pub const WINDOW_SOLID: Color = rgb8(0x00, 0x00, 0x00);
/// A window's title, on its header banner: the client's `GameFontNormal` gold.
pub const WINDOW_TITLE: Color = rgb8(0xFF, 0xD1, 0x00);
/// A flat coin's letter (issue #19), in the colour of its metal.
pub const COIN_GOLD: Color = rgb8(0xFF, 0xD7, 0x00);
pub const COIN_SILVER: Color = rgb8(0xC7, 0xC7, 0xCF);
pub const COIN_COPPER: Color = rgb8(0xC8, 0x7F, 0x4A);
/// The client's dialog background, untinted, and the banner over the window's top edge.
pub const SKIN_WINDOW_ART: Color = Color::WHITE;
/// A list row under the pointer and the picked one, flat.
pub const ROW_HOVER: Color = rgb8(0x33, 0x2E, 0x27);
pub const ROW_SELECTED: Color = rgb8(0x4A, 0x3C, 0x22);
/// How strongly the client's list highlight shows on the picked row and, fainter, under the
/// pointer. The client adds that texture; Bevy UI blends it, so drawn whole it is a bright bar that
/// hides the row's text (issue #23). First guesses, for the owner to judge on the client.
pub const LIST_PICKED_ALPHA: f32 = 0.4;
pub const LIST_HOVER_ALPHA: f32 = 0.2;
/// A flat check box's mark, and the flat big button's edge and glow.
pub const CHECK_MARK: Color = rgb8(0xFF, 0xD1, 0x00);
pub const BIG_BUTTON_EDGE: Color = rgb8(0xFF, 0xD1, 0x00);
pub const BIG_BUTTON_GLOW: Color = rgb8(0xFF, 0xD1, 0x00);
/// The flash over a button the frame it is activated, fading to nothing.
pub const PRESS_FLASH: Color = rgba8(0xFF, 0xF4, 0xC0, 0x70);

// Spacing, in logical pixels: `UiScale` multiplies them all.
pub const SPACE_XS: f32 = 2.0;
pub const SPACE_S: f32 = 4.0;
pub const SPACE_M: f32 = 8.0;
pub const SPACE_L: f32 = 12.0;
pub const SPACE_XL: f32 = 16.0;
pub const BORDER_WIDTH: f32 = 1.0;
pub const FOCUS_WIDTH: f32 = 2.0;
/// How wide a client border's cell is drawn: the dialog's 32-pixel cells at half, the tooltip's
/// 16-pixel ones as they are (`skin.rs`).
pub const SKIN_DIALOG_EDGE: f32 = 16.0;
pub const SKIN_TOOLTIP_EDGE: f32 = 16.0;
/// A rounded card's rim (issue #23, `pieces::round_rim`): how far in the drawn edge reaches, the
/// client's own tooltip inset for its 16-pixel border cells, so a picture inside sits clear of it;
/// the corners' radius; and the flat rim's line, where the client is not read.
pub const RIM_WIDTH: f32 = 5.0;
pub const ROUND_RADIUS: f32 = 8.0;
pub const ROUND_LINE: f32 = 2.0;

// Font sizes.
pub const FONT_SMALL: f32 = 12.0;
pub const FONT_BODY: f32 = 14.0;
pub const FONT_HEADING: f32 = 16.0;
pub const FONT_TITLE: f32 = 20.0;
/// Floating combat text (spec 10 §3.6): a crit is larger.
pub const FONT_FLOAT: f32 = 18.0;
pub const FONT_FLOAT_CRIT: f32 = 26.0;
/// A floating unit name, at a fixed screen size, and a guild hero's `<Guild>` line under it (`[PRES-127]`).
pub const FONT_NAMEPLATE: f32 = 13.0;
pub const FONT_NAMEPLATE_GUILD: f32 = 11.0;

// Fixed widget sizes.
pub const ICON_SMALL: f32 = 24.0;
pub const ICON: f32 = 36.0;
pub const PORTRAIT: f32 = 48.0;
pub const BAR_HEIGHT: f32 = 16.0;
/// An item tooltip's rank progress bar, thin under its caption (issue #71, `[PRES-142]`).
pub const TOOLTIP_PROGRESS_HEIGHT: f32 = 5.0;
/// A floating text's box, which its words are centred in, and how far it rises over its life.
pub const FLOAT_WIDTH: f32 = 220.0;
pub const FLOAT_RISE: f32 = 56.0;
/// Successive texts on one unit start this far to either side, so they do not sit on each other.
pub const FLOAT_STAGGER: f32 = 22.0;
/// A floating name's box, which its lines are centred in, and how far above the head socket its bottom sits.
pub const NAMEPLATE_WIDTH: f32 = 240.0;
pub const NAMEPLATE_LIFT: f32 = 6.0;
/// The ability flash's size over a party unit's body (`[PRES-046]`).
pub const ICON_FLASH: f32 = 36.0;
/// How far the ability flash slides down the screen while it fades, in UI px (two thirds of its size).
pub const FLASH_SLIDE: f32 = 24.0;
/// Under the ticker panel's tabs: the height its 8 lines of small text took before the damage meter
/// shared the panel, so either tab is the same size (`[PRES-045]`).
pub const TICKER_BODY_HEIGHT: f32 = 8.0 * FONT_SMALL * 1.2;
// The run's HUD's sizes (issue #6, `[PRES-047]`).
pub const HUD_EDGE_WIDTH: f32 = 1.0;
pub const HUD_FRAME_WIDTH: f32 = 220.0;
pub const HUD_HEALTH_HEIGHT: f32 = 24.0;
pub const HUD_POWER_HEIGHT: f32 = 6.0;
pub const HUD_XP_HEIGHT: f32 = 2.0;
/// The cast bar, detached under its frame by [`HUD_CAST_GAP`], its icon a square of its height.
pub const HUD_CAST_HEIGHT: f32 = 16.0;
pub const HUD_CAST_GAP: f32 = 2.0;
/// Between frames in a column.
pub const HUD_FRAME_GAP: f32 = 6.0;
/// Between a frame and its auras, and between aura icons.
pub const HUD_AURA_GAP: f32 = 2.0;
pub const HUD_AURA_ICON: f32 = 22.0;
/// How far an aura's picture reaches past its box on each side, hiding the icon's baked border.
pub const HUD_AURA_ZOOM: f32 = 2.0;
/// Aura icons in a row before the next row.
pub const HUD_AURAS_PER_ROW: usize = 6;
/// The rows of aura icons beside a frame; more auras than fit fold into a `+N` icon.
pub const HUD_AURA_ROWS: usize = 2;
/// Aura icons in a row of the party buff row under the party frames (issue #13), which is
/// [`HUD_FRAME_WIDTH`] wide: as many icons and their gaps as fit it. It has [`HUD_AURA_ROWS`] rows.
pub const HUD_PARTY_AURAS_PER_ROW: usize = 9;
/// The combat hotbar under a party frame (issue #68, `[PRES-140]`): a Native button's side (issue #69:
/// twice issue #68's 20, then about 10% smaller by the owner's `/fix`, so 36), the gap between buttons, and the gap above the row, each times the party
/// frame's fitted scale. A Flat button is [`HUD_FLAT_HOTBAR_ICON`], in a row of its own under the cast
/// slot.
pub const HUD_HOTBAR_ICON: f32 = 36.0;
/// A Flat hotbar button's side at full size (issue #69 D1 (b)): twice the cast slot it shared before.
pub const HUD_FLAT_HOTBAR_ICON: f32 = 2.0 * HUD_CAST_HEIGHT;
pub const HUD_HOTBAR_GAP: f32 = 2.0;
pub const HUD_HOTBAR_ABOVE: f32 = 2.0;
/// A hotbar button's shade while it cools down (the aura sweep's), and over every button of a hero
/// who is down.
pub const HOTBAR_SHADE: Color = AURA_SWEEP;
pub const HOTBAR_DOWN: Color = rgba8(0x20, 0x20, 0x20, 0xC8);
/// The gold outline round the hotbar button of the ability being cast.
pub const HOTBAR_LIT_EDGE: f32 = 1.0;
/// The pop and shake of a hotbar button when its hero uses or starts casting its ability (issue #70,
/// `[PRES-141]`): its peak size, the whole animation in real seconds, the share of it spent growing,
/// the first swing of the wobble in degrees, and the full swings over the animation.
pub const HOTBAR_POP_SCALE: f32 = 1.3;
pub const HOTBAR_POP_SECS: f32 = 0.4;
pub const HOTBAR_POP_RISE: f32 = 0.2;
pub const HOTBAR_SHAKE_DEG: f32 = 8.0;
pub const HOTBAR_SHAKE_SWINGS: f32 = 3.0;
/// The rank-up celebration on the paper doll (issue #71 D6 (a), `[PRES-143]`): the whole of it in real
/// seconds; the slot's pop (the hotbar's curve, bigger and slower); the purple ring bursting out of the
/// slot (its time, its last size against the slot's, its edge); and the "+N" / "Rank up!" words rising
/// over the doll (how far they rise, and the share of the time spent fading in and out).
pub const RANK_UP_SECS: f32 = 1.5;
pub const RANK_UP_POP_SECS: f32 = 0.7;
pub const RANK_UP_POP_RISE: f32 = 0.25;
pub const RANK_UP_POP_SCALE: f32 = 1.7;
pub const RANK_UP_SHAKE_DEG: f32 = 12.0;
pub const RANK_UP_SHAKE_SWINGS: f32 = 3.0;
pub const RANK_UP_RING_SECS: f32 = 0.8;
pub const RANK_UP_RING_SCALE: f32 = 2.6;
pub const RANK_UP_RING_EDGE: f32 = 3.0;
pub const RANK_UP_COLOUR: Color = BAR_XP;
pub const RANK_UP_WORDS_RISE: f32 = 48.0;
pub const RANK_UP_WORDS_FADE_IN: f32 = 0.1;
pub const RANK_UP_WORDS_FADE_OUT: f32 = 0.3;
/// The purple dot on a paper-doll slot whose item has copies ready to merge (issue #71, `[PRES-143]`).
pub const MERGE_DOT: Color = BAR_XP;
/// Inside a bar: the room between its text and its ends.
pub const HUD_TEXT_INSET: f32 = 4.0;
/// An aura's seconds and stacks.
pub const FONT_HUD_SMALL: f32 = 10.0;

// The Native HUD's sizes (issue #36, `[PRES-128]`), in the client's UI units, read from the 1.12
// client's FrameXML (`Interface\FrameXML\*.xml` in `patch.MPQ`) and measured in its files. A place is
// a top-left offset from the frame's top-left.
/// `PartyFrameTemplates.xml` `PartyMemberFrameTemplate`: the frame is 128 by 53.
pub const NATIVE_PARTY_FRAME: Vec2 = Vec2::new(128.0, 53.0);
/// Its art, `UI-PartyFrame` 128 by 64, `TOPLEFT` at (0, -2): it starts 2 above the frame.
pub const NATIVE_PARTY_ART: Vec2 = Vec2::new(128.0, 64.0);
pub const NATIVE_PARTY_ART_AT: Vec2 = Vec2::new(0.0, -2.0);
/// `$parentPortrait` 37 by 37 at `TOPLEFT` (7, -6).
pub const NATIVE_PARTY_PORTRAIT: f32 = 37.0;
pub const NATIVE_PARTY_PORTRAIT_AT: Vec2 = Vec2::new(7.0, 6.0);
/// The hero's spec icon left of the party frame, outside its art: this game's, not the client's (the
/// 1.12 party frame has no spec icon; issue #41 D1 (a)), a square this big with this gap to the
/// frame, both scaled with the frame.
pub const NATIVE_PARTY_SPEC_ICON: f32 = 24.0;
pub const NATIVE_PARTY_SPEC_GAP: f32 = 2.0;
/// `$parentName` `BOTTOMLEFT` (50, 43): its bottom 43 above the frame's bottom, 10 below its top.
pub const NATIVE_PARTY_NAME_AT: Vec2 = Vec2::new(50.0, 10.0);
/// `$parentHealthBar` and `$parentManaBar`, 70 by 8 at `TOPLEFT` (47, -12) and (47, -21).
pub const NATIVE_PARTY_BAR: Vec2 = Vec2::new(70.0, 8.0);
pub const NATIVE_PARTY_HEALTH_AT: Vec2 = Vec2::new(47.0, 12.0);
pub const NATIVE_PARTY_POWER_AT: Vec2 = Vec2::new(47.0, 21.0);
/// A Native enemy frame: the client's `TargetFrameBackground` with the name band and both bars, plus
/// the level box joined to the band's right end; no client frame art and no portrait (issue #36
/// round 4). Its origin is the band's top-left.
pub const NATIVE_TARGET_FRAME: Vec2 = Vec2::new(138.0, 41.0);
/// `TargetFrameNameBackground` 119 by 19, and `TargetFrameBackground` 119 by 41 at the same place,
/// behind the name band and both bars.
pub const NATIVE_TARGET_NAME_BAND: Vec2 = Vec2::new(119.0, 19.0);
pub const NATIVE_TARGET_BACKING: Vec2 = Vec2::new(119.0, 41.0);
pub const NATIVE_TARGET_BAND_AT: Vec2 = Vec2::new(0.0, 0.0);
/// `TargetName`'s centre, the middle of the name band.
pub const NATIVE_TARGET_NAME_CENTRE: Vec2 = Vec2::new(59.5, 9.5);
/// The level's box, the band's height and square, joined to the band's right end.
pub const NATIVE_TARGET_LEVEL_BOX: Vec2 = Vec2::new(19.0, 19.0);
pub const NATIVE_TARGET_LEVEL_AT: Vec2 = Vec2::new(119.0, 0.0);
/// `TargetFrameHealthBar` and `TargetFrameManaBar`, 119 by 12, 19 and 30 below the band's top (the
/// client's (-106, -41) and (-106, -52) against the band's (-106, -22)).
pub const NATIVE_TARGET_BAR: Vec2 = Vec2::new(119.0, 12.0);
pub const NATIVE_TARGET_HEALTH_AT: Vec2 = Vec2::new(0.0, 19.0);
pub const NATIVE_TARGET_POWER_AT: Vec2 = Vec2::new(0.0, 30.0);
/// `CastingBarFrame.xml`: the bar is 195 by 13 (the Native HUD draws it at its frame's width).
pub const NATIVE_CAST_BAR: Vec2 = Vec2::new(195.0, 13.0);
/// `CastingBarBorder` 256 by 64, `TOP` (0, 28): centred on the bar, its top 28 above the bar's.
pub const NATIVE_CAST_BORDER: Vec2 = Vec2::new(256.0, 64.0);
pub const NATIVE_CAST_BORDER_RISE: f32 = 28.0;
/// What of the border is drawn, measured in `UI-CastingBar-Border` ((22,16)-(234,48) of 256 by 64):
/// round the stock bar it reaches 12 above, 7 below and 9 past each end. The cast slot keeps that room.
pub const NATIVE_CAST_ABOVE: f32 = 12.0;
pub const NATIVE_CAST_BELOW: f32 = 7.0;
pub const NATIVE_CAST_SIDE: f32 = 9.0;
/// `CastingBarSpark` 32 by 32, `CENTER` on the fill's edge, `alphaMode="ADD"`.
pub const NATIVE_CAST_SPARK: f32 = 32.0;
/// `BuffFrame.xml` `BuffButtonTemplate`: a 30 by 30 icon, its time left in `GameFontNormalSmall`
/// under it (`BuffButtonDurationTemplate`, `TOP` on the icon's bottom), its stacks `BOTTOMRIGHT`
/// (-2, 2). `BuffButtonHarmful`'s frame is 33 by 32 round it.
pub const NATIVE_AURA_ICON: f32 = 30.0;
pub const NATIVE_AURA_BORDER: Vec2 = Vec2::new(33.0, 32.0);
pub const NATIVE_AURA_STACK_INSET: f32 = 2.0;
/// The debuff frame's rim in `UI-Debuff-Overlays`, measured: 3 of its 33 by 32 on every side, so the
/// icon shows through a 27 by 26 window (I36.4).
pub const NATIVE_AURA_RIM: f32 = 3.0;
/// The time-left line under an aura icon: `GameFontNormalSmall`'s height.
pub const NATIVE_AURA_TIMER: f32 = 12.0;
/// Between a frame and the next, and between aura icons: the party frames' 10 (`PartyFrame.xml`
/// anchors each `-10` under the one before's pet frame) and the target debuffs' 3.
pub const NATIVE_FRAME_GAP: f32 = 10.0;
pub const NATIVE_AURA_GAP: f32 = 3.0;
/// The smallest the Native frames are drawn when a column does not fit: the enemy frames (issue #36
/// D1) and the party frames (rev 2, the owner's `/revise B`).
pub const NATIVE_SCALE_MIN: f32 = 0.6;
/// The smallest the party frames are drawn, in both themes: below [`NATIVE_SCALE_MIN`] since issue #69,
/// whose larger hotbar rows make five Native party rows need less than 0.6 (about 0.596 with 36 px
/// buttons) in the smallest window (`[PRES-047]`).
pub const PARTY_SCALE_MIN: f32 = 0.5;
/// The smallest a fitted Native frame's bar words shrink to (issue #36 D5 (a)).
pub const NATIVE_BAR_TEXT_MIN: f32 = 7.0;
/// The meter/log panel.
pub const HUD_PANEL_WIDTH: f32 = 300.0;
pub const HUD_PANEL_HEADER: f32 = 18.0;
/// A Native chat tab's label starts after the tab's left end (`ChatTabTemplate`'s `$parentText` is
/// anchored to `$parentLeft`'s right, 16 wide), and its right end is as wide (issue #37).
pub const NATIVE_CHAT_TAB_END: f32 = 16.0;
/// The meter/log panel's height: its edges, header strip and body (`player/ticker.rs` builds it from
/// the parts).
pub const HUD_PANEL_HEIGHT: f32 = 2.0 * HUD_EDGE_WIDTH + HUD_PANEL_HEADER + TICKER_BODY_HEIGHT;
/// One line of [`FONT_HUD_SMALL`] text, as the layout sets it (the font's size × 1.2).
pub const HUD_SMALL_LINE: f32 = FONT_HUD_SMALL * 1.2;
pub const HUD_TAB_UNDERLINE_HEIGHT: f32 = 2.0;
pub const HUD_METER_BAR_HEIGHT: f32 = 18.0;
pub const LIST_ROW: f32 = 24.0;
pub const GRID_CELL: f32 = 40.0;
pub const CARD_WIDTH: f32 = 200.0;
pub const MODAL_WIDTH: f32 = 320.0;
/// A boss loot pop-up's item icon (issue #7, `[PRES-113]`): big enough to read on a phone at 100 %.
pub const LOOT_ICON: f32 = 64.0;
/// A boss loot card's width: an icon, a name in two lines, and a toggle a thumb can hit.
pub const LOOT_CARD_WIDTH: f32 = 184.0;
/// The quality-coloured ring round a loot icon.
pub const LOOT_ICON_RING: f32 = 3.0;
/// The loot pop-up's big buttons: padding round the label, so the target is finger-sized.
pub const LOOT_BUTTON_PAD: f32 = 14.0;
/// A Need, Greed or Pass button's picture (issue #12): the client draws its group-loot buttons at
/// 32, a little larger here for a thumb.
pub const LOOT_ROLL_BUTTON: f32 = 40.0;
/// The flat roll button's edge, which turns [`ROLL_PICKED`] on the picked answer.
pub const LOOT_ROLL_EDGE: f32 = 2.0;
/// The small dice or coin beside a roll on the loot results (issue #12).
pub const LOOT_ROLL_MARK: f32 = 18.0;
/// The native loot strip (issue #37 D1 (a), `[PRES-129]`): `LootFrame.xml`'s
/// `GroupLootFrameTemplate`, at its stock sizes. The frame is 243 by 84; here 84 is its least height,
/// as our extras under the name make it taller.
pub const NATIVE_LOOT_WIDTH: f32 = 243.0;
pub const NATIVE_LOOT_HEIGHT: f32 = 84.0;
/// Its backdrop's `EdgeSize` 32, and the `BackgroundInsets` (left 11, right 12, top 12, bottom 11)
/// the gold fill stands in.
pub const NATIVE_LOOT_EDGE: f32 = 32.0;
pub const NATIVE_LOOT_INSET_LEFT: f32 = 11.0;
pub const NATIVE_LOOT_INSET_RIGHT: f32 = 12.0;
pub const NATIVE_LOOT_INSET_TOP: f32 = 12.0;
pub const NATIVE_LOOT_INSET_BOTTOM: f32 = 11.0;
/// `$parentSlotTexture`: `UI-EmptySlot`, 64 by 64 at (3, 3) from the top-left.
pub const NATIVE_LOOT_SLOT: f32 = 64.0;
pub const NATIVE_LOOT_SLOT_AT: f32 = 3.0;
/// `$parentIconFrame`: the 34 by 34 icon, 15 in and down from the slot's top-left.
pub const NATIVE_LOOT_ICON: f32 = 34.0;
pub const NATIVE_LOOT_ICON_AT: f32 = NATIVE_LOOT_SLOT_AT + 15.0;
/// `$parentNameFrame`: `UI-Merchant-LabelSlots`, 128 by 64, its left edge 9 back over the slot's
/// right and its middle 10 below the slot's.
pub const NATIVE_LOOT_PLATE_WIDTH: f32 = 128.0;
pub const NATIVE_LOOT_PLATE_HEIGHT: f32 = 64.0;
pub const NATIVE_LOOT_PLATE_LEFT: f32 = NATIVE_LOOT_SLOT_AT + NATIVE_LOOT_SLOT - 9.0;
pub const NATIVE_LOOT_PLATE_TOP: f32 =
    NATIVE_LOOT_SLOT_AT + NATIVE_LOOT_SLOT / 2.0 + 10.0 - NATIVE_LOOT_PLATE_HEIGHT / 2.0;
/// `$parentName`: 90 by 30, its left 5 back over the slot's right and its middle 5 above the slot's.
pub const NATIVE_LOOT_NAME_WIDTH: f32 = 90.0;
pub const NATIVE_LOOT_NAME_HEIGHT: f32 = 30.0;
pub const NATIVE_LOOT_NAME_LEFT: f32 = NATIVE_LOOT_SLOT_AT + NATIVE_LOOT_SLOT - 5.0;
pub const NATIVE_LOOT_NAME_TOP: f32 =
    NATIVE_LOOT_SLOT_AT + NATIVE_LOOT_SLOT / 2.0 - 5.0 - NATIVE_LOOT_NAME_HEIGHT / 2.0;
/// The name's font size: `GameFontNormalSmall`'s 10.
pub const NATIVE_LOOT_NAME_FONT: f32 = 10.0;
/// `$parentDecoration`: the gold dragon, 120 by 120, 30 left of and 15 above the frame's top-left.
pub const NATIVE_LOOT_DRAGON: f32 = 120.0;
pub const NATIVE_LOOT_DRAGON_LEFT: f32 = -30.0;
pub const NATIVE_LOOT_DRAGON_TOP: f32 = -15.0;
/// `$parentCorner`: 32 by 32, 6 in from the right and 7 down.
pub const NATIVE_LOOT_CORNER: f32 = 32.0;
pub const NATIVE_LOOT_CORNER_RIGHT: f32 = 6.0;
pub const NATIVE_LOOT_CORNER_TOP: f32 = 7.0;
/// The roll buttons' 32 by 32: `$parentRollButton` (Need) 37 in from the right and 14 down,
/// `$parentGreedButton` under it (2 left, 2 up), `$parentPassButton` (a `UIPanelCloseButton`, 32)
/// with its top-right 5 out from the corner's.
pub const NATIVE_LOOT_ROLL: f32 = 32.0;
pub const NATIVE_LOOT_NEED_RIGHT: f32 = 37.0;
pub const NATIVE_LOOT_NEED_TOP: f32 = 14.0;
pub const NATIVE_LOOT_GREED_RIGHT: f32 = NATIVE_LOOT_NEED_RIGHT + 2.0;
pub const NATIVE_LOOT_GREED_TOP: f32 = NATIVE_LOOT_NEED_TOP + NATIVE_LOOT_ROLL - 2.0;
pub const NATIVE_LOOT_PASS_RIGHT: f32 = NATIVE_LOOT_CORNER_RIGHT - 5.0;
pub const NATIVE_LOOT_PASS_TOP: f32 = NATIVE_LOOT_CORNER_TOP - 5.0;
/// The gap between stacked strips: `GroupLootFrame2`'s `y="15"` over `GroupLootFrame1`.
pub const NATIVE_LOOT_GAP: f32 = 15.0;
pub const TOAST_WIDTH: f32 = 240.0;
/// A window (issue #19): the header banner over its top edge, the crest in its top-left corner, and
/// the room round its body. The banner is the client's header art, 40 tall, at three quarters. It
/// grows with its title (issue #20) from [`WINDOW_HEADER_WIDTH`], the art's own width at that scale,
/// and keeps [`WINDOW_HEADER_PAD`] either side of the title: the art's ornamented end and a gap.
pub const WINDOW_HEADER_WIDTH: f32 = 104.0;
pub const WINDOW_HEADER_HEIGHT: f32 = 30.0;
pub const WINDOW_HEADER_PAD: f32 = 14.0 + SPACE_M;
pub const WINDOW_CREST: f32 = 40.0;
pub const WINDOW_PAD: f32 = 14.0;
/// How far the selected bottom tab stands up into its window (`[PRES-119]`).
pub const TAB_RAISE: f32 = 3.0;
/// A coin beside a sum of money (issue #19): the client's 16-pixel coin, a little smaller for a line of
/// body text. Flat, it holds the coin's letter in the coin's colour.
pub const COIN: f32 = 13.0;
/// Between a count and its coin.
pub const COIN_GAP: f32 = 1.0;
/// The hub window's header row: its left edge clears the crest.
pub const HUB_HEADER_INDENT: f32 = WINDOW_CREST - WINDOW_PAD + SPACE_S;
/// The hub's Log out (issue #23, `[PRES-119]`): a square icon button in the window's top-right
/// corner, [`LOG_OUT_INSET`] in from its edges, short enough to end above the window's body.
pub const LOG_OUT: f32 = 28.0;
pub const LOG_OUT_INSET: f32 = SPACE_S;
/// The guild's level, a round badge on the hub's crest (issue #21, `[PRES-119]`), like the level
/// circle on the client's unit frames.
pub const LEVEL_BADGE: f32 = 18.0;
/// A check box, drawn at the client's 32 less its glow; a flat one's mark is inset this far.
pub const CHECK_BOX: f32 = 22.0;
pub const CHECK_MARK_INSET: f32 = 5.0;
/// A selectable list row's leading portrait.
pub const LIST_PORTRAIT: f32 = 20.0;
/// The Guild Hall's roster row (issue #21, `[PRES-120]`): three pictures of one size, each in the
/// action button's slot frame (the face, the class crest, the spec icon), and the name.
pub const ROSTER_ROW: f32 = 48.0;
pub const ROSTER_ICON: f32 = 40.0;
/// The gold dot on a roster row's spec icon while a talent waits to be picked (issue #21, D5 (b)).
pub const TALENT_DOT: f32 = 10.0;
/// The class crest in a portrait's corner.
pub const CREST_BADGE: f32 = 14.0;
/// The roster's share of the Guild Hall's width, and the Dungeons window's (percent).
pub const HALL_ROSTER_SHARE: f32 = 30.0;
pub const HALL_DUNGEONS_SHARE: f32 = 30.0;
/// The Heroes tab's Heroes window and hero window, as shares of its width (issue #26, percent); the
/// bank window takes the rest.
pub const SHEET_ROSTER_SHARE: f32 = 22.0;
pub const SHEET_HERO_SHARE: f32 = 48.0;
/// The Missions tab's Board and Send windows, as shares of its width (issue #61, percent); the Active
/// window takes the rest.
pub const MISSIONS_BOARD_SHARE: f32 = 36.0;
pub const MISSIONS_SEND_SHARE: f32 = 32.0;
/// A mission board row (issue #61, `[PRES-134]`): the mission's icon, then its name and two lines.
pub const MISSION_ROW: f32 = 60.0;
/// A hero's face on an active mission's card.
pub const MISSION_FACE: f32 = 32.0;
/// The paper doll's slots (issue #26, `[PRES-125]`): sized from the room, a column of eight and the
/// weapon row under it, between these sides, this far apart.
pub const PAPER_SLOT_MIN: f32 = 22.0;
pub const PAPER_SLOT_MAX: f32 = 46.0;
pub const PAPER_SLOT_GAP: f32 = 4.0;
/// The model's space between the slot columns is at least this many slots wide.
pub const PAPER_MODEL_SLOTS: f32 = 1.5;
/// The Heroes tab's bank grid (issue #26): seven cells to a row as the client's bank, this far apart,
/// each as wide as the window allows up to the item slot's own side, never under the paper doll's least.
/// The cells touch (issue #27 D4 (a)): each stands on the bag's socket, so they join into one frame.
pub const BANK_COLUMNS: usize = 7;
pub const BANK_GAP: f32 = 0.0;
/// The flat bank (issue #27 D4 (a)), where the client's socket is not in: one solid dark plate under
/// the grid, with an edge this wide round its outside, and each cell a thin socket edge of its own.
pub const BANK_PLATE: Color = rgb8(0x0B, 0x0A, 0x09);
pub const BANK_SOCKET_EDGE: Color = rgb8(0x4A, 0x46, 0x40);
pub const BANK_SOCKET_EDGE_WIDTH: f32 = 1.0;
pub const BANK_FRAME_EDGE: f32 = 2.0;
/// The Guild bank tab's grid (issue #29 D5 (a)) shows at least this many rows of sockets.
pub const BANK_MIN_ROWS: usize = 4;
/// The Guild bank tab's Heroes and Item windows, as shares of its width (issue #29 D1 (a), percent);
/// the bank window takes the rest.
pub const BANK_HEROES_SHARE: f32 = 22.0;
pub const BANK_ITEM_SHARE: f32 = 26.0;
/// The Guild bank tab's filter icons (issue #29 D4 (a)) and the picked item's icon in the Item window.
pub const BANK_FILTER: f32 = 28.0;
pub const BANK_PICKED_ITEM: f32 = 56.0;
/// A hero's portrait under *Equip on* in the Guild bank's Item window (issue #29 D3 (a)).
pub const BANK_EQUIP_PORTRAIT: f32 = 36.0;
/// A *Sell all* square's quality edge, as alpha, while it has nothing to sell (issue #29 D7 (a)).
pub const BANK_SALE_OFF_ALPHA: f32 = 0.35;
/// The tint a *Sell all* square's gear icon is drawn with while it has nothing to sell (issue #30 D2
/// (a)): greyed and faded with its edge.
pub const BANK_SALE_OFF_TINT: Color = Color::srgba(0.5, 0.5, 0.5, BANK_SALE_OFF_ALPHA);
/// The tint an inventory item the hero cannot wear yet is drawn with (issue #33): greyed and faded.
pub const HELD_UNWEARABLE_TINT: Color = Color::srgba(0.5, 0.5, 0.5, 0.5);
/// The stats column beside the paper doll, as a share of the hero window's width (percent).
pub const SHEET_STATS_SHARE: f32 = 42.0;
/// The Dungeons window's banner (`[PRES-121]`): the picked dungeon's loading screen, cropped to a wide
/// band, its name and levels over it.
pub const DUNGEON_BANNER: f32 = 64.0;
/// A dungeon's row in the Dungeons window: its name and range over its best result.
pub const DUNGEON_ROW: f32 = 40.0;
/// A main-menu save row: three lines (`[PRES-133]`).
pub const SAVE_ROW: f32 = 62.0;
/// The main menu's Saves window.
pub const MENU_SAVES_WIDTH: f32 = 440.0;
/// A level range against the party's level, in the client's quest colours.
pub const QUEST_TRIVIAL: Color = rgb8(0x80, 0x80, 0x80);
pub const QUEST_EASY: Color = rgb8(0x40, 0xC0, 0x40);
pub const QUEST_FAIR: Color = rgb8(0xFF, 0xFF, 0x00);
pub const QUEST_HARD: Color = rgb8(0xFF, 0x80, 0x40);
pub const QUEST_DEADLY: Color = rgb8(0xFF, 0x20, 0x20);
/// A party place's name plate (issue #21, round 2) is sized by the star (`hall::stage::star_layout`);
/// this is only its frame's starting height, before the star places it.
pub const PLATE_MIN_HEIGHT: f32 = 24.0;
/// The solid black under a party plate's name and line (issue #21 round 3) and under a roster row
/// (issue #21 round 4).
pub const PLATE_FILL: Color = rgb8(0x00, 0x00, 0x00);
/// The spec's icon on a party plate, before the name (issue #23): small enough for the plate of the
/// smallest star at UI scale 1.5.
pub const PLATE_ICON: f32 = 18.0;
/// An empty party place's backing in its frame's open middle (issue #23, D4 (ii)): black, translucent
/// so the view still shows through, faintly. A first guess for the owner.
pub const EMPTY_PLACE_FILL: Color = rgba8(0x00, 0x00, 0x00, 0x99);
/// The tint an empty place's role icon is drawn with: faded, at about 0.7.
pub const EMPTY_ROLE_TINT: Color = Color::srgba(1.0, 1.0, 1.0, 0.7);
/// The role icon's width, as a share of the empty place's opening.
pub const EMPTY_ROLE_SHARE: f32 = 0.4;
/// The glue big button: the client's 156 by 33 stone face (issue #20), a little larger.
pub const BIG_BUTTON_WIDTH: f32 = 170.0;
pub const BIG_BUTTON_HEIGHT: f32 = 36.0;
/// The big button's glow pulses between these alphas, once every [`BIG_GLOW_PERIOD`] seconds.
pub const BIG_GLOW_MIN: f32 = 0.25;
pub const BIG_GLOW_MAX: f32 = 0.9;
pub const BIG_GLOW_PERIOD: f32 = 1.6;
/// Flat, the glow is a gold wash over the face: this share of the client glow's alpha, so the label reads.
pub const BIG_GLOW_FLAT_SCALE: f32 = 0.3;
/// The press feel (`[PRES-120]`): a pressed button's text moves this far right and down, as the
/// client's `PushedTextOffset` does, and an activated one flashes for this long.
pub const PRESS_OFFSET: f32 = 1.5;
pub const PRESS_FLASH_SECS: f32 = 0.15;
pub const DIAGNOSTICS_WIDTH: f32 = 380.0;
/// A one-line text field, such as hero creation's name.
pub const FIELD_WIDTH: f32 = 200.0;
/// Hero creation's column of pickers, the preview to its right.
pub const CREATION_WIDTH: f32 = 520.0;
/// A tooltip's width, as the client's are about.
pub const TOOLTIP_WIDTH: f32 = 280.0;
/// How many comparison panels stack in one column beside a tooltip (`[PRES-115]`).
pub const TOOLTIP_COMPARE_PER_COLUMN: usize = 2;
/// The hero sheet's slot names, a column wide.
pub const SHEET_LABEL_WIDTH: f32 = 96.0;

/// What covers the scene as it moves to a fight and back, at `alpha`, and on a wipe.
pub fn swirl(alpha: f32) -> Color {
    Color::srgba(0.0, 0.0, 0.0, alpha)
}

/// A HUD bar's flat fill: its colour a shade deeper, so the HUD does not glare (issue #6 rounds 2-3,
/// `[PRES-047]`). Scales sRGB red, green and blue by [`HUD_FILL_DEPTH`] and keeps alpha.
pub fn hud_fill(colour: Color) -> Color {
    let c = colour.to_srgba();
    Color::srgba(
        c.red * HUD_FILL_DEPTH,
        c.green * HUD_FILL_DEPTH,
        c.blue * HUD_FILL_DEPTH,
        c.alpha,
    )
}

/// The empty part of a smooth HUD bar of `fill`: that colour at [`HUD_BACKDROP_MIX`] over the ground,
/// so missing health still reads as the unit's (`[PRES-047]`).
pub fn hud_backdrop(fill: Color) -> Color {
    let fill = fill.to_srgba();
    let ground = HUD_GROUND_SOLID.to_srgba();
    let mix = |a: f32, b: f32| b + (a - b) * HUD_BACKDROP_MIX;
    Color::srgb(
        mix(fill.red, ground.red),
        mix(fill.green, ground.green),
        mix(fill.blue, ground.blue),
    )
}

// The mission reward pop-up (issue #62, `[PRES-137]`).
/// A reward tile's side: about twice the bank's slot.
pub const REWARD_TILE: f32 = 2.0 * ITEM_SLOT;
/// The mission's icon at the top of the pop-up.
pub const REWARD_MISSION_ICON: f32 = 32.0;
/// The outcome title, large.
pub const FONT_REWARD_TITLE: f32 = 34.0;
/// The backdrop behind the pop-up: darker than a confirm's.
pub const REWARD_BACKDROP: Color = rgba8(0x00, 0x00, 0x00, 0xD8);
/// The glow behind the tiles, its texture's side, its colour at the centre, and how far it reaches
/// past the tile row on each side.
pub const REWARD_GLOW_TEXELS: u32 = 64;
pub const REWARD_GLOW: Color = rgba8(0xFF, 0xC8, 0x40, 0x70);
pub const REWARD_GLOW_REACH: f32 = 90.0;
/// A tile's width with its label under it.
pub const REWARD_TILE_WIDTH: f32 = 120.0;
/// Each tile pops in over this long, this long after the one before, overshooting to this scale.
pub const REWARD_POP_SECS: f32 = 0.25;
pub const REWARD_POP_GAP: f32 = 0.12;
pub const REWARD_POP_PEAK: f32 = 1.15;
/// The share of a tile's pop spent growing to the peak; the rest settles back to 1.
pub const REWARD_POP_RISE: f32 = 0.6;

// Behaviour that shows.
pub const BAR_TWEEN_SECS: f32 = 0.25;
/// The loot pop-up scales in from [`LOOT_POP_FROM`] to full size over this long, easing out.
pub const LOOT_POP_SECS: f32 = 0.2;
pub const LOOT_POP_FROM: f32 = 0.8;
/// Each item's rolls tick up for this long, one item after another (`[PRES-114]`).
pub const LOOT_ROLL_SECS: f32 = 0.6;
/// The winner's row grows to this and back as it pops.
pub const LOOT_WIN_SCALE: f32 = 1.12;
/// How strongly the winner's row is tinted in its item's quality colour.
pub const LOOT_WIN_TINT: f32 = 0.35;
/// A guild win's ring grows and fades over this.
pub const LOOT_BURST_SECS: f32 = 0.5;
/// With auto-pick on, the loot results close by themselves this long after their animation ends
/// (issue #15, `[PRES-114]`).
pub const LOOT_AUTO_CLOSE_SECS: f32 = 4.0;
pub const TOAST_SECS: f32 = 4.0;
/// How long a boss's name stays over the scene.
pub const BANNER_SECS: f32 = 3.0;
/// Past this many, the oldest goes, so a burst cannot run off the screen.
pub const TOAST_MAX: usize = 5;
/// How often the open diagnostics panel rereads what it shows.
pub const DIAGNOSTICS_REFRESH_SECS: f32 = 0.25;
/// Logical pixels per line of the wheel.
pub const SCROLL_LINE: f32 = 24.0;

// Stacking.
/// `Run::Choice`, under any modal.
/// Floating combat text: over the scene, under the swirl (`Z_OVERLAY - 2`) and the banner.
pub const Z_FLOAT: i32 = Z_OVERLAY - 3;
/// The ability flash on a body: just under floating text, so a number over it stays readable.
pub const Z_FLASH: i32 = Z_FLOAT - 1;
/// Floating unit names: over the 3D scene and under every UI root, the HUD frames, floating text and every
/// overlay included (`[PRES-127]`).
pub const Z_NAMEPLATE: i32 = -1;
pub const Z_OVERLAY: i32 = 90;
/// Export and import's panel: over Settings' panel on the main menu, under a confirm.
pub const Z_TRANSFER: i32 = Z_OVERLAY + 5;
pub const Z_MODAL: i32 = 100;
/// Over a modal, as it has to work in every state (`[PRES-080]`).
pub const Z_DIAGNOSTICS: i32 = 500;
/// The splash at launch (`[PRES-132]`): over every screen and modal, under the diagnostics, tooltips
/// and toasts.
pub const Z_SPLASH: i32 = 400;
/// A tooltip, over whatever it explains, a modal included.
pub const Z_TOOLTIP: i32 = 600;
pub const Z_TOAST: i32 = 1000;

/// `[PRES-061]` The settings slider's range.
pub const UI_SCALE_MIN: f32 = 0.75;
pub const UI_SCALE_MAX: f32 = 1.5;

/// A slider's value as `UiScale` may hold it.
pub fn clamp_ui_scale(scale: f32) -> f32 {
    scale.clamp(UI_SCALE_MIN, UI_SCALE_MAX)
}

/// The UI font at a size from above.
pub fn text_font(fonts: &UiFonts, size: f32) -> TextFont {
    TextFont {
        font: fonts.body.clone(),
        font_size: size,
        ..default()
    }
}

/// A size from this file for text already spawned, keeping its font (floating combat text's crit).
pub fn resize(font: &mut TextFont, size: f32) {
    if font.font_size != size {
        font.font_size = size;
    }
}

/// A line of text in the UI font.
pub fn text(fonts: &UiFonts, value: impl Into<String>, size: f32, colour: Color) -> impl Bundle {
    (Text::new(value), text_font(fonts, size), TextColor(colour))
}

/// A dark edge, for text over a fill of any colour.
pub fn text_shadow() -> TextShadow {
    TextShadow {
        offset: Vec2::splat(BORDER_WIDTH),
        color: TEXT_SHADOW,
    }
}

/// The client's drop shadow on its text (issue #37, `[PRES-129]`): `MasterFont` in
/// `Interface/FrameXML/Fonts.xml`, which every game font inherits, has `<Shadow>` offset `x="1"
/// y="-1"` (right and down) in black. That is [`text_shadow`], so this is it.
pub fn client_text_shadow() -> TextShadow {
    text_shadow()
}

/// A class's colour by content id (`class:warrior`); one content does not know is plain text.
pub fn class_colour(class: &str) -> Color {
    match class.strip_prefix("class:").unwrap_or(class) {
        "warrior" => rgb8(0xC7, 0x9C, 0x6E),
        "paladin" => rgb8(0xF5, 0x8C, 0xBA),
        "hunter" => rgb8(0xAB, 0xD4, 0x73),
        "rogue" => rgb8(0xFF, 0xF5, 0x69),
        "priest" => rgb8(0xFF, 0xFF, 0xFF),
        "shaman" => rgb8(0x00, 0x70, 0xDE),
        "mage" => rgb8(0x69, 0xCC, 0xF0),
        "warlock" => rgb8(0x94, 0x82, 0xC9),
        "druid" => rgb8(0xFF, 0x7D, 0x0A),
        _ => TEXT,
    }
}

/// An item quality's colour. `[PRES-061]` Never alone: [`quality_label`] goes with it.
pub fn quality_colour(quality: Quality) -> Color {
    match quality {
        Quality::Poor => rgb8(0x9D, 0x9D, 0x9D),
        Quality::Common => rgb8(0xFF, 0xFF, 0xFF),
        Quality::Uncommon => rgb8(0x1E, 0xFF, 0x00),
        Quality::Rare => rgb8(0x00, 0x70, 0xDD),
        Quality::Epic => rgb8(0xA3, 0x35, 0xEE),
    }
}

/// `[PRES-061]` What the colour says, in words.
pub fn quality_label(quality: Quality) -> &'static str {
    match quality {
        Quality::Poor => "Poor",
        Quality::Common => "Common",
        Quality::Uncommon => "Uncommon",
        Quality::Rare => "Rare",
        Quality::Epic => "Epic",
    }
}

/// A hero's rarity reuses the item colours (spec 10 §3.8).
pub fn rarity_colour(rarity: Rarity) -> Color {
    quality_colour(rarity_quality(rarity))
}

/// `[PRES-061]` What the colour says, in words.
pub fn rarity_label(rarity: Rarity) -> &'static str {
    quality_label(rarity_quality(rarity))
}

/// `[PRES-061]` The item quality whose colour a hero's rarity shares (a recruit tile's edge).
pub fn rarity_quality(rarity: Rarity) -> Quality {
    match rarity {
        Rarity::Common => Quality::Common,
        Rarity::Uncommon => Quality::Uncommon,
        Rarity::Rare => Quality::Rare,
        Rarity::Epic => Quality::Epic,
    }
}

/// A boon's downside, and anything else a choice says against itself (spec 10 §3.7).
pub const DOWNSIDE: Color = rgb8(0xFF, 0x4D, 0x4D);
/// A tooltip's stat bonus and effect text, the client's green.
pub const UPSIDE: Color = rgb8(0x1E, 0xFF, 0x00);
/// A sell price.
pub const TEXT_MONEY: Color = rgb8(0xFF, 0xD1, 0x00);

/// A boon's name by its category (spec 10 §3.7). `[PRES-061]` The card says the category in words too.
pub fn boon_colour(category: BoonCategory) -> Color {
    match category {
        BoonCategory::Offense => rgb8(0xFF, 0x80, 0x40),
        BoonCategory::Defense => rgb8(0x8C, 0xB4, 0xFF),
        BoonCategory::Healing => rgb8(0x5C, 0xE0, 0x6C),
        BoonCategory::Utility => rgb8(0xFF, 0xD1, 0x00),
        BoonCategory::Cursed => rgb8(0xB0, 0x6C, 0xE8),
    }
}

/// Combat text by school, the client's own combat-log colours.
pub fn school_colour(school: School) -> Color {
    match school {
        School::Physical => rgb8(0xFF, 0xFF, 0x00),
        School::Holy => rgb8(0xFF, 0xE6, 0x80),
        School::Fire => rgb8(0xFF, 0x80, 0x00),
        School::Nature => rgb8(0x4D, 0xFF, 0x4D),
        School::Frost => rgb8(0x80, 0xFF, 0xFF),
        School::Shadow => rgb8(0x80, 0x80, 0xFF),
        School::Arcane => rgb8(0xFF, 0x80, 0xFF),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Spec 10 §3.8's hex values.
    #[test]
    fn class_colours_are_the_specs() {
        for (class, hex) in [
            ("class:warrior", "C79C6E"),
            ("class:paladin", "F58CBA"),
            ("class:hunter", "ABD473"),
            ("class:rogue", "FFF569"),
            ("class:priest", "FFFFFF"),
            ("class:shaman", "0070DE"),
            ("class:mage", "69CCF0"),
            ("class:warlock", "9482C9"),
            ("class:druid", "FF7D0A"),
        ] {
            assert_eq!(
                class_colour(class).to_srgba().to_hex(),
                format!("#{hex}"),
                "{class}"
            );
        }
        assert_eq!(class_colour("class:bard"), TEXT);
    }

    // [PRES-061] Each colour has its word, and a rarity says what the same quality says.
    #[test]
    fn quality_and_rarity_are_said_in_words() {
        assert_eq!(quality_label(Quality::Poor), "Poor");
        for rarity in Rarity::ALL {
            let quality = rarity_quality(rarity);
            assert_eq!(rarity_colour(rarity), quality_colour(quality));
            assert_eq!(rarity_label(rarity), quality_label(quality));
        }
    }

    // [PRES-047] issue #13 A row of the party buff row's icons and their gaps fits a frame's width.
    #[test]
    fn nine_party_auras_fit_a_frame_width() {
        let icons = HUD_PARTY_AURAS_PER_ROW as f32;
        let row = icons * HUD_AURA_ICON + (icons - 1.0) * HUD_AURA_GAP;
        assert!(row <= HUD_FRAME_WIDTH, "{row} > {HUD_FRAME_WIDTH}");
        let more = row + HUD_AURA_GAP + HUD_AURA_ICON;
        assert!(more > HUD_FRAME_WIDTH, "a tenth icon would fit too: {more}");
    }

    // [PRES-061] The slider stops at its ends.
    #[test]
    fn the_ui_scale_stays_on_the_slider() {
        assert_eq!(clamp_ui_scale(0.1), UI_SCALE_MIN);
        assert_eq!(clamp_ui_scale(1.0), 1.0);
        assert_eq!(clamp_ui_scale(9.0), UI_SCALE_MAX);
    }

    // [PRES-047] A bar's empty part is its own colour, dimmed: the same hue, darker.
    #[test]
    fn a_hud_backdrop_keeps_the_hue_and_is_darker() {
        for fill in [
            HUD_HOSTILE,
            class_colour("class:warrior"),
            BAR_MANA,
            BAR_ENERGY,
        ] {
            let back = hud_backdrop(fill);
            let (fill_hsv, back_hsv) = (Hsva::from(fill), Hsva::from(back));
            assert!(
                (fill_hsv.hue - back_hsv.hue).abs() < 1.0,
                "{fill:?} {back:?}"
            );
            assert!(back_hsv.value < fill_hsv.value, "{fill:?} {back:?}");
            assert_eq!(back.alpha(), 1.0);
        }
    }

    // [PRES-047] A HUD bar's fill is its colour a shade deeper: the same hue, darker, alpha kept.
    #[test]
    fn a_hud_fill_is_the_same_hue_deeper() {
        for colour in [
            HUD_HOSTILE,
            class_colour("class:rogue"),
            class_colour("class:priest"),
            BAR_MANA,
        ] {
            let (c, d) = (colour.to_srgba(), hud_fill(colour).to_srgba());
            let (cs, ds) = ([c.red, c.green, c.blue], [d.red, d.green, d.blue]);
            for i in 0..3 {
                assert!(ds[i] <= cs[i], "{c:?} {d:?}");
                for j in 0..3 {
                    // The same channel order: the same hue.
                    assert_eq!(cs[i] < cs[j], ds[i] < ds[j], "{c:?} {d:?}");
                }
            }
            let luma = |s: [f32; 3]| 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2];
            assert!(luma(ds) < luma(cs), "{c:?} {d:?}");
            assert_eq!(d.alpha, c.alpha);
        }
    }

    // [PRES-047] Round 3: another shade deeper than round 2's 0.7.
    #[test]
    fn the_hud_fill_is_deeper_than_round_two() {
        let rogue = class_colour("class:rogue").to_srgba();
        let deep = hud_fill(class_colour("class:rogue")).to_srgba();
        assert!(deep.green <= 0.6 * rogue.green, "{rogue:?} {deep:?}");
    }

    // Floating text and the stub's school-coloured visuals (task 4.3.5) are one table.
    #[test]
    fn school_colours_are_the_renderers() {
        use crate::tables::fx::school_name;
        for school in [
            School::Physical,
            School::Holy,
            School::Fire,
            School::Nature,
            School::Frost,
            School::Shadow,
            School::Arcane,
        ] {
            let [r, g, b] = idle_render::tile::school_rgb(school_name(school)).expect("a school");
            assert_eq!(school_colour(school), rgb8(r, g, b), "{school:?}");
        }
    }
}
