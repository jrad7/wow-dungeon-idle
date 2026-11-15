//! The client's frame textures over the flat theme (spec 10 §3.8, task 5.4.5, Phase 4's D8).
//!
//! A frame says what it would wear with a [`Skin`]: a panel the dialog border, a card or a unit
//! frame the tooltip border, the hover window the same border filled opaque, a button the panel
//! button, a bar's fill the status bar. It is spawned in the flat theme's colours, which it keeps
//! when nothing better comes: on the stub, which reads no client, and for any file the client or
//! the page's export lacks. Where a renderer can read the client, `UiSkin` asks it for each
//! [`Part`]'s file; as each arrives, every frame that wears it is dressed, including those already
//! on screen. Dressing clears the flat colours and adds an [`ImageNode`], which neither moves nor
//! sizes anything, so a screen's layout is the same with and without it.
//!
//! The client draws a frame's border from an eight-cell strip (`Backdrop` with an `edgeFile`): left,
//! right, top, bottom, then the four corners, the top and bottom stored a quarter turn anticlockwise.
//! [`compose_backdrop`] turns one into an image Bevy can nine-slice. The strip is read the frame it
//! arrives, as the engine's UI images are the render world's alone, and Bevy takes their pixels away
//! when it uploads them at the end of that frame.
//!
//! `ui/theme.rs` keeps the sizes and colours (`[PRES-060]`); this file knows the client's files and
//! the layout of what is in them.
//!
//! Tags: PRES-060, PRES-091.

use std::collections::BTreeMap;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::button::{Disabled, UiButton};
use super::containers::{BottomTab, TabButton};
use super::pieces::OpaqueFill;
use super::theme;

/// What a frame wears once the client's textures are in.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skin {
    /// `UI-DialogBox-Border`: panels and modals.
    Dialog,
    /// `UI-Tooltip-Border`: cards and the HUD's frames, at the client's see-through fill.
    Tooltip,
    /// `UI-Tooltip-Border` with an opaque fill: the hover window (issue #9).
    Tip,
    /// `UI-Panel-Button-*`, or the character sheet's tabs on a tab. Its face follows its state.
    Button,
    /// `UI-StatusBar`, in the colour the bar was given.
    StatusBar,
    /// `UI-GroupLoot-{Dice,Coin,Pass}-*`: a roll button's picture (issue #12). Its face follows the
    /// button's state (`roll_button.rs`).
    Roll(RollFace),
    /// `UI-DialogBox-Border` with nothing inside it: a window's edge, over its background (issue #19).
    Window,
    /// `UI-DialogBox-Background`: a window's fill.
    WindowBackground,
    /// `UI-DialogBox-Header`: the banner over a window's top edge that its title sits on.
    WindowHeader,
    /// `UI-CheckBox-*`: a check box. Its face, mark and highlight follow its state (`pieces.rs`).
    CheckBox,
    /// `Glues-BigButton-*`: the log-in screen's big button. Its face and glow follow its state.
    BigButton,
    /// `UI-GroupLoot-Pass-*`, the red "no" sign: a cancel box (issue #20). Its face follows its state
    /// (`pieces.rs`).
    CancelBox,
    /// Any part drawn whole, as it is: a crest.
    Art(Part),
    /// One coin of `UI-MoneyIcons`: gold, silver or copper (issue #19).
    Coin(Coin),
    /// `UI-GuildButton-PublicNote-*`, the guild roster's note button: an edit button (issue #21). Its
    /// face follows its state (`pieces.rs`).
    EditButton,
    /// `UI-Panel-MinimizeButton-*`, `UIPanelCloseButton`'s faces: a panel's close button in Native
    /// (issue #37, `[PRES-129]`). Its face follows its state (`style_dressed_buttons`).
    Close,
}

/// A coin in `UI-MoneyIcons`, which holds gold, silver and copper side by side, a quarter of its width
/// each, as the client's `MoneyFrame` crops them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Coin {
    Gold,
    Silver,
    Copper,
}

impl Coin {
    /// Its share of the file's width, left to right.
    fn span(self) -> (f32, f32) {
        match self {
            Coin::Gold => (0.0, 0.25),
            Coin::Silver => (0.25, 0.5),
            Coin::Copper => (0.5, 0.75),
        }
    }
}

/// One of the boss loot pop-up's answers, and the client's group-loot picture for it (issue #12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RollFace {
    /// The white dice.
    Need,
    /// The gold coin.
    Greed,
    /// The red cross.
    Pass,
}

impl RollFace {
    pub const ALL: [RollFace; 3] = [RollFace::Need, RollFace::Greed, RollFace::Pass];

    /// The word under the picture, and all the stub shows.
    pub fn caption(self) -> &'static str {
        match self {
            RollFace::Need => "Need",
            RollFace::Greed => "Greed",
            RollFace::Pass => "Pass",
        }
    }

    /// Its parts: up, down, and the highlight drawn over either on hover.
    pub fn parts(self) -> [Part; 3] {
        match self {
            RollFace::Need => [Part::NeedUp, Part::NeedDown, Part::NeedHighlight],
            RollFace::Greed => [Part::GreedUp, Part::GreedDown, Part::GreedHighlight],
            RollFace::Pass => [Part::PassUp, Part::PassDown, Part::PassHighlight],
        }
    }
}

/// One of the client files a skin is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    DialogBorder,
    TooltipBorder,
    /// The tooltip border's file again, around [`theme::SKIN_TIP_FILL`].
    TipBorder,
    ButtonUp,
    ButtonDown,
    ButtonDisabled,
    TabActive,
    TabInactive,
    StatusBar,
    NeedUp,
    NeedDown,
    NeedHighlight,
    GreedUp,
    GreedDown,
    GreedHighlight,
    PassUp,
    PassDown,
    PassHighlight,
    /// The dialog border's file again, around nothing: a window's edge over its background.
    WindowBorder,
    DialogBackground,
    DialogHeader,
    ButtonHighlight,
    CheckUp,
    CheckDown,
    CheckMark,
    CheckHighlight,
    ListHighlight,
    BigUp,
    BigDown,
    BigHighlight,
    BigGlow,
    CrestHorde,
    CrestAlliance,
    Coins,
    /// `UI-DialogBox-Divider`: a line between two parts of a column (issue #21).
    DialogDivider,
    /// `UI-DialogBox-Gold-Border`, around nothing: the gold edge on a picked row (issue #21).
    GoldBorder,
    /// `UI-DialogBox-Gold-Background`: an empty party plate's fill (issue #21).
    GoldBackground,
    /// `UI-Quickslot2`, the action button's slot: a frame around a picture (issue #21).
    SlotFrame,
    /// The tooltip border's file again, around nothing: a rounded card's rim (issue #23).
    RoundRim,
    /// `UI-GuildButton-PublicNote-Up` / `-Disabled`: the edit button (issue #21).
    EditUp,
    EditDisabled,
    /// `UI-PaperDoll-Slot-*`: the paper doll's empty-slot pictures (issue #26). The client shows the
    /// chest's for the back, a finger's for both rings, a trinket's for both trinkets.
    DollSlotHead,
    DollSlotNeck,
    DollSlotShoulder,
    DollSlotChest,
    DollSlotWrists,
    DollSlotHands,
    DollSlotWaist,
    DollSlotLegs,
    DollSlotFeet,
    DollSlotFinger,
    DollSlotTrinket,
    DollSlotMainHand,
    DollSlotSecondaryHand,
    DollSlotRanged,
    /// `UI-EmptySlot-Disabled`: an empty cell of the bank's grid (issue #26).
    EmptySlot,
    /// `ButtonHilight-Square`: an item button under the pointer (issue #26).
    ItemHover,
    /// `CheckButtonHilight`: the picked item button (issue #26).
    ItemPicked,
    /// One socket of `UI-Bag-4x4`'s grid, cut divider to divider: a bank cell's ground, so the cells
    /// join into one frame (issue #27 D4 (a)).
    BagSocket,
    /// The Native HUD's unit-frame art (issue #36, `[PRES-128]`): `UI-PartyFrame`, a party member's
    /// frame, portrait hole on the left.
    PartyFrame,
    /// `UI-TargetingFrame`, an enemy's frame, portrait hole on the right.
    TargetFrame,
    /// `UI-TargetingFrame-Elite`, the same with the gold dragon: an elite's and a boss's.
    TargetFrameElite,
    /// `UI-TargetingFrame-LevelBackground`: the band an enemy's name sits on, tinted by reaction.
    TargetNameBackground,
    /// `UI-CastingBar-Border`: the casting bar's frame.
    CastBorder,
    /// `UI-CastingBar-Spark`: the light at the casting bar's fill edge, added over it.
    CastSpark,
    /// The debuff frame in `UI-Debuff-Overlays`, tinted by debuff type: what 1.12's `BuffFrame.xml` and
    /// `TargetFrame.xml` put round a debuff (not `UI-Debuff-Border`, which they do not use).
    DebuffBorder,
    /// `ChatFrameBackground`: the chat frame's ground, tinted by the client's chat colour and alpha
    /// (issue #37, `[PRES-129]`): the Native run panel's body.
    ChatBackground,
    /// `ChatFrameTab`: a chat tab, its 16-wide ends kept (`ChatTabTemplate`).
    ChatTab,
    /// The native loot strip's furniture (issue #37 D1 (a), `GroupLootFrameTemplate` in
    /// `LootFrame.xml`): `UI-DialogBox-Gold-Border` at the template's `EdgeSize` 32, round nothing,
    /// the bind-on-pickup backdrop `GroupLootFrame_OnShow` sets.
    LootBorder,
    /// `UI-EmptySlot`: the strip's item slot, whole, 64 by 64.
    LootSlot,
    /// `UI-Merchant-LabelSlots`: the plate the item's name sits on, whole, 128 by 64.
    LootNamePlate,
    /// `UI-DialogBox-Gold-Dragon`: the bind-on-pickup dragon over the strip's top-left corner.
    GoldDragon,
    /// `UI-DialogBox-Gold-Corner`: the strip's top-right corner piece, the gold form.
    GoldCorner,
    /// `Common-Input-Border`: a text field in Native (issue #37), `InputBoxTemplate`'s left, middle
    /// and right.
    InputBorder,
    /// `UI-Panel-MinimizeButton-Up`, `-Down`, `-Highlight`: `UIPanelCloseButton`'s faces, whole.
    CloseUp,
    CloseDown,
    CloseHighlight,
    /// `MiniMap-TrackingBorder`: the minimap button's round ring, the hub's level badge in Native.
    TrackingRing,
}

impl Part {
    pub const ALL: [Part; 78] = [
        Part::DialogBorder,
        Part::TooltipBorder,
        Part::TipBorder,
        Part::ButtonUp,
        Part::ButtonDown,
        Part::ButtonDisabled,
        Part::TabActive,
        Part::TabInactive,
        Part::StatusBar,
        Part::NeedUp,
        Part::NeedDown,
        Part::NeedHighlight,
        Part::GreedUp,
        Part::GreedDown,
        Part::GreedHighlight,
        Part::PassUp,
        Part::PassDown,
        Part::PassHighlight,
        Part::WindowBorder,
        Part::DialogBackground,
        Part::DialogHeader,
        Part::ButtonHighlight,
        Part::CheckUp,
        Part::CheckDown,
        Part::CheckMark,
        Part::CheckHighlight,
        Part::ListHighlight,
        Part::BigUp,
        Part::BigDown,
        Part::BigHighlight,
        Part::BigGlow,
        Part::CrestHorde,
        Part::CrestAlliance,
        Part::Coins,
        Part::DialogDivider,
        Part::GoldBorder,
        Part::GoldBackground,
        Part::SlotFrame,
        Part::RoundRim,
        Part::EditUp,
        Part::EditDisabled,
        Part::DollSlotHead,
        Part::DollSlotNeck,
        Part::DollSlotShoulder,
        Part::DollSlotChest,
        Part::DollSlotWrists,
        Part::DollSlotHands,
        Part::DollSlotWaist,
        Part::DollSlotLegs,
        Part::DollSlotFeet,
        Part::DollSlotFinger,
        Part::DollSlotTrinket,
        Part::DollSlotMainHand,
        Part::DollSlotSecondaryHand,
        Part::DollSlotRanged,
        Part::EmptySlot,
        Part::ItemHover,
        Part::ItemPicked,
        Part::BagSocket,
        Part::PartyFrame,
        Part::TargetFrame,
        Part::TargetFrameElite,
        Part::TargetNameBackground,
        Part::CastBorder,
        Part::CastSpark,
        Part::DebuffBorder,
        Part::ChatBackground,
        Part::ChatTab,
        Part::LootBorder,
        Part::LootSlot,
        Part::LootNamePlate,
        Part::GoldDragon,
        Part::GoldCorner,
        Part::InputBorder,
        Part::CloseUp,
        Part::CloseDown,
        Part::CloseHighlight,
        Part::TrackingRing,
    ];

    /// The client's file, as the asset list names it (`[PRES-091]`).
    pub fn file(self) -> &'static str {
        match self {
            Part::DialogBorder | Part::WindowBorder => {
                "Interface/DialogFrame/UI-DialogBox-Border.blp"
            }
            Part::DialogBackground => "Interface/DialogFrame/UI-DialogBox-Background.blp",
            Part::DialogHeader => "Interface/DialogFrame/UI-DialogBox-Header.blp",
            Part::ButtonHighlight => "Interface/Buttons/UI-Panel-Button-Highlight.blp",
            Part::CheckUp => "Interface/Buttons/UI-CheckBox-Up.blp",
            Part::CheckDown => "Interface/Buttons/UI-CheckBox-Down.blp",
            Part::CheckMark => "Interface/Buttons/UI-CheckBox-Check.blp",
            Part::CheckHighlight => "Interface/Buttons/UI-CheckBox-Highlight.blp",
            Part::ListHighlight => "Interface/Buttons/UI-Listbox-Highlight.blp",
            Part::BigUp => "Interface/Glues/Common/Glues-BigButton-Up.blp",
            Part::BigDown => "Interface/Glues/Common/Glues-BigButton-Down.blp",
            Part::BigHighlight => "Interface/Glues/Common/Glues-BigButton-Highlight.blp",
            Part::BigGlow => "Interface/Glues/Common/Glues-BigButton-Glow.blp",
            Part::CrestHorde => "Interface/TargetingFrame/UI-PVP-Horde.blp",
            Part::CrestAlliance => "Interface/TargetingFrame/UI-PVP-Alliance.blp",
            Part::Coins => "Interface/MoneyFrame/UI-MoneyIcons.blp",
            Part::DialogDivider => "Interface/DialogFrame/UI-DialogBox-Divider.blp",
            Part::GoldBorder | Part::LootBorder => {
                "Interface/DialogFrame/UI-DialogBox-Gold-Border.blp"
            }
            Part::LootSlot => "Interface/Buttons/UI-EmptySlot.blp",
            Part::LootNamePlate => "Interface/MerchantFrame/UI-Merchant-LabelSlots.blp",
            Part::GoldDragon => "Interface/DialogFrame/UI-DialogBox-Gold-Dragon.blp",
            Part::GoldCorner => "Interface/DialogFrame/UI-DialogBox-Gold-Corner.blp",
            Part::GoldBackground => "Interface/DialogFrame/UI-DialogBox-Gold-Background.blp",
            Part::SlotFrame => "Interface/Buttons/UI-Quickslot2.blp",
            Part::EditUp => "Interface/Buttons/UI-GuildButton-PublicNote-Up.blp",
            Part::EditDisabled => "Interface/Buttons/UI-GuildButton-PublicNote-Disabled.blp",
            Part::DollSlotHead => "Interface/PaperDoll/UI-PaperDoll-Slot-Head.blp",
            Part::DollSlotNeck => "Interface/PaperDoll/UI-PaperDoll-Slot-Neck.blp",
            Part::DollSlotShoulder => "Interface/PaperDoll/UI-PaperDoll-Slot-Shoulder.blp",
            Part::DollSlotChest => "Interface/PaperDoll/UI-PaperDoll-Slot-Chest.blp",
            Part::DollSlotWrists => "Interface/PaperDoll/UI-PaperDoll-Slot-Wrists.blp",
            Part::DollSlotHands => "Interface/PaperDoll/UI-PaperDoll-Slot-Hands.blp",
            Part::DollSlotWaist => "Interface/PaperDoll/UI-PaperDoll-Slot-Waist.blp",
            Part::DollSlotLegs => "Interface/PaperDoll/UI-PaperDoll-Slot-Legs.blp",
            Part::DollSlotFeet => "Interface/PaperDoll/UI-PaperDoll-Slot-Feet.blp",
            Part::DollSlotFinger => "Interface/PaperDoll/UI-PaperDoll-Slot-Finger.blp",
            Part::DollSlotTrinket => "Interface/PaperDoll/UI-PaperDoll-Slot-Trinket.blp",
            Part::DollSlotMainHand => "Interface/PaperDoll/UI-PaperDoll-Slot-MainHand.blp",
            Part::DollSlotSecondaryHand => {
                "Interface/PaperDoll/UI-PaperDoll-Slot-SecondaryHand.blp"
            }
            Part::DollSlotRanged => "Interface/PaperDoll/UI-PaperDoll-Slot-Ranged.blp",
            Part::EmptySlot => "Interface/Buttons/UI-EmptySlot-Disabled.blp",
            Part::ItemHover => "Interface/Buttons/ButtonHilight-Square.blp",
            Part::ItemPicked => "Interface/Buttons/CheckButtonHilight.blp",
            Part::BagSocket => "Interface/ContainerFrame/UI-Bag-4x4.blp",
            Part::PartyFrame => "Interface/TargetingFrame/UI-PartyFrame.blp",
            Part::TargetFrame => "Interface/TargetingFrame/UI-TargetingFrame.blp",
            Part::TargetFrameElite => "Interface/TargetingFrame/UI-TargetingFrame-Elite.blp",
            Part::TargetNameBackground => {
                "Interface/TargetingFrame/UI-TargetingFrame-LevelBackground.blp"
            }
            Part::CastBorder => "Interface/CastingBar/UI-CastingBar-Border.blp",
            Part::CastSpark => "Interface/CastingBar/UI-CastingBar-Spark.blp",
            Part::DebuffBorder => "Interface/Buttons/UI-Debuff-Overlays.blp",
            Part::ChatBackground => "Interface/ChatFrame/ChatFrameBackground.blp",
            Part::ChatTab => "Interface/ChatFrame/ChatFrameTab.blp",
            Part::InputBorder => "Interface/Common/Common-Input-Border.blp",
            Part::CloseUp => "Interface/Buttons/UI-Panel-MinimizeButton-Up.blp",
            Part::CloseDown => "Interface/Buttons/UI-Panel-MinimizeButton-Down.blp",
            Part::CloseHighlight => "Interface/Buttons/UI-Panel-MinimizeButton-Highlight.blp",
            Part::TrackingRing => "Interface/Minimap/MiniMap-TrackingBorder.blp",
            Part::TooltipBorder | Part::TipBorder | Part::RoundRim => {
                "Interface/Tooltips/UI-Tooltip-Border.blp"
            }
            Part::ButtonUp => "Interface/Buttons/UI-Panel-Button-Up.blp",
            Part::ButtonDown => "Interface/Buttons/UI-Panel-Button-Down.blp",
            Part::ButtonDisabled => "Interface/Buttons/UI-Panel-Button-Disabled.blp",
            Part::TabActive => "Interface/PaperDollInfoFrame/UI-Character-ActiveTab.blp",
            Part::TabInactive => "Interface/PaperDollInfoFrame/UI-Character-InActiveTab.blp",
            Part::StatusBar => "Interface/TargetingFrame/UI-StatusBar.blp",
            Part::NeedUp => "Interface/Buttons/UI-GroupLoot-Dice-Up.blp",
            Part::NeedDown => "Interface/Buttons/UI-GroupLoot-Dice-Down.blp",
            Part::NeedHighlight => "Interface/Buttons/UI-GroupLoot-Dice-Highlight.blp",
            Part::GreedUp => "Interface/Buttons/UI-GroupLoot-Coin-Up.blp",
            Part::GreedDown => "Interface/Buttons/UI-GroupLoot-Coin-Down.blp",
            Part::GreedHighlight => "Interface/Buttons/UI-GroupLoot-Coin-Highlight.blp",
            Part::PassUp => "Interface/Buttons/UI-GroupLoot-Pass-Up.blp",
            Part::PassDown => "Interface/Buttons/UI-GroupLoot-Pass-Down.blp",
            Part::PassHighlight => "Interface/Buttons/UI-GroupLoot-Pass-Highlight.blp",
        }
    }

    /// How the file is drawn once it is in.
    fn cut(self) -> Cut {
        match self {
            // `UIPanelButtonTemplate`: the button is the file's top-left 80 by 22, its ends 12 wide
            // (the `Left`, `Middle`, `Right` texture coordinates).
            Part::ButtonUp | Part::ButtonDown | Part::ButtonDisabled | Part::ButtonHighlight => {
                Cut::Ends {
                    rect: Rect::new(0.0, 0.0, 80.0, 22.0),
                    left: 12.0,
                    right: 12.0,
                }
            }
            // The glue button's stone face, measured in the files (issue #20): (50,16)-(205,48) in
            // the up file and (51,17)-(206,49) in the down one, both 256 by 64. One rect holds both,
            // so the down face's pixel of offset still shows as the press.
            Part::BigUp | Part::BigDown => Cut::Piece { rect: BIG_FACE },
            // The header's banner, measured (issue #20): only (58,0)-(197,40) of its 256 by 64 is
            // drawn, and its first and last 14 columns are the ornamented ends.
            Part::DialogHeader => Cut::Ends {
                rect: HEADER_ART,
                left: HEADER_END,
                right: HEADER_END,
            },
            // `CharacterFrameTabButtonTemplate`, its ends at 0.15625 and 0.84375 of 128, less the
            // transparent columns either side. The art hangs from a frame above it, and the hub's tabs
            // stand on what is under them, so it is turned over.
            Part::TabActive | Part::TabInactive => Cut::Ends {
                rect: Rect::new(6.0, 0.0, 119.0, 32.0),
                left: 14.0,
                right: 11.0,
            },
            // The group-loot pictures are a whole square each (`GroupLootFrameTemplate`'s 32 by 32).
            Part::StatusBar
            | Part::NeedUp
            | Part::NeedDown
            | Part::NeedHighlight
            | Part::GreedUp
            | Part::GreedDown
            | Part::GreedHighlight
            | Part::PassUp
            | Part::PassDown
            | Part::PassHighlight
            | Part::DialogBackground
            | Part::CheckUp
            | Part::CheckDown
            | Part::CheckMark
            | Part::CheckHighlight
            | Part::ListHighlight
            | Part::CrestHorde
            | Part::CrestAlliance
            | Part::Coins
            // The note button's 16 by 16 is drawn whole, as the guild roster does (issue #21).
            | Part::EditUp
            | Part::EditDisabled
            // The gold dialog fill is stretched over an empty plate, as the client stretches it over
            // a dialog (issue #21).
            | Part::GoldBackground
            // The glow and highlight are drawn whole, on a layer that reaches past the button so
            // the file's face lines up with it (`pieces::outset`).
            | Part::BigHighlight
            | Part::BigGlow
            // An item button's pictures fill its icon's square, as the client sets them as the
            // button's icon (issue #26); its two highlights cover the whole button.
            | Part::DollSlotHead
            | Part::DollSlotNeck
            | Part::DollSlotShoulder
            | Part::DollSlotChest
            | Part::DollSlotWrists
            | Part::DollSlotHands
            | Part::DollSlotWaist
            | Part::DollSlotLegs
            | Part::DollSlotFeet
            | Part::DollSlotFinger
            | Part::DollSlotTrinket
            | Part::DollSlotMainHand
            | Part::DollSlotSecondaryHand
            | Part::DollSlotRanged
            | Part::ItemHover
            | Part::ItemPicked
            // The Native HUD's art is drawn whole at the stock sizes (issue #36): the party frame's
            // 128 by 64 from the frame's top-left, the name band stretched over the name, the spark's
            // 32 by 32 at the fill's edge.
            | Part::PartyFrame
            | Part::TargetNameBackground
            | Part::CastSpark
            // `FloatingChatFrame.xml`'s `$parentBackground`: the 16 by 16 file over the whole frame.
            | Part::ChatBackground
            // `GroupLootFrameTemplate`'s slot, name plate and corner are drawn whole at their stock
            // sizes; the dragon's 128 by 128 squeezed to the template's 120.
            | Part::LootSlot
            | Part::LootNamePlate
            | Part::GoldDragon
            | Part::GoldCorner
            // `UIPanelCloseButton`'s faces: the 32 by 32 files, whole.
            | Part::CloseUp
            | Part::CloseDown
            | Part::CloseHighlight => Cut::Whole,
            // `InputBoxTemplate`'s `Left`, `Middle`, `Right`: texture coordinates 0-0.0625,
            // 0.0625-0.9375 and 0.9375-1 across, 0-0.625 down, of the 128 by 32 file.
            Part::InputBorder => Cut::Ends {
                rect: INPUT_BORDER_ART,
                left: INPUT_BORDER_END,
                right: INPUT_BORDER_END,
            },
            // `Minimap.xml` draws the ring 64 by 64 from the frame's top-left; the ring and its
            // shadow are the file's top-left 38 by 38 (measured from its alpha), the rest empty.
            Part::TrackingRing => Cut::Piece {
                rect: TRACKING_RING_ART,
            },
            // `ChatTabTemplate`'s `Left`, `Middle`, `Right`: texture coordinates 0-0.25, 0.25-0.75
            // and 0.75-1 of the 64 by 32 file, so 16-wide ends round a stretched middle.
            Part::ChatTab => Cut::Ends {
                rect: CHAT_TAB_ART,
                left: CHAT_TAB_END,
                right: CHAT_TAB_END,
            },
            // The cast border round a bar narrower than the stock 195 (I36.4): its ornamented ends
            // kept, its plain middle stretched or squeezed, so a party frame's cast bar keeps the
            // client's ends.
            Part::CastBorder => Cut::Ends {
                rect: CAST_BORDER_ART,
                left: CAST_BORDER_END,
                right: CAST_BORDER_END,
            },
            // `TargetFrame.xml`'s `TexCoords left="0.09375" right="1.0" top="0" bottom="0.78125"`:
            // the frame's 232 by 100 is (24,0)-(256,100) of the 256 by 128.
            Part::TargetFrame | Part::TargetFrameElite => Cut::Piece {
                rect: TARGET_FRAME_ART,
            },
            // `BuffButtonHarmful`'s `TexCoords left="0.296875" right="0.5703125" top="0"
            // bottom="0.515625"` of the 128 by 64.
            Part::DebuffBorder => Cut::Piece { rect: DEBUFF_BORDER_ART },
            // The bank's empty cell has its own frame round (10,10)-(54,54) of its 64 by 64
            // (measured, issue #26); the inside of it is drawn, in the slot frame as an icon is.
            Part::EmptySlot => Cut::Piece { rect: EMPTY_SLOT_ART },
            Part::DialogBorder => Cut::Backdrop {
                edge: theme::SKIN_DIALOG_EDGE,
                fill: theme::SKIN_DIALOG_FILL,
            },
            Part::TooltipBorder => Cut::Backdrop {
                edge: theme::SKIN_TOOLTIP_EDGE,
                fill: theme::SKIN_TOOLTIP_FILL,
            },
            Part::TipBorder => Cut::Backdrop {
                edge: theme::SKIN_TOOLTIP_EDGE,
                fill: theme::SKIN_TIP_FILL,
            },
            Part::WindowBorder => Cut::Backdrop {
                edge: theme::SKIN_DIALOG_EDGE,
                fill: theme::TRANSPARENT,
            },
            // The tooltip's rounded edge round nothing: it lies over a card (issue #23).
            Part::RoundRim => Cut::Backdrop {
                edge: theme::SKIN_TOOLTIP_EDGE,
                fill: theme::TRANSPARENT,
            },
            // The gold strip is laid out as the dialog border's, its rim in the outer 13 of each
            // 32-pixel cell (measured, issue #21); drawn thinner, as a row is not a dialog.
            Part::GoldBorder => Cut::Backdrop {
                edge: theme::GOLD_EDGE_SKIN,
                fill: theme::TRANSPARENT,
            },
            // `GroupLootFrameTemplate`'s backdrop: `EdgeSize` 32, the file's 32-pixel cells at 1:1.
            Part::LootBorder => Cut::Backdrop {
                edge: theme::NATIVE_LOOT_EDGE,
                fill: theme::TRANSPARENT,
            },
            // The divider's bar, measured (issue #21): (0,0)-(193,16) of its 256 by 32, its first and
            // last 5 columns the taller end caps.
            Part::DialogDivider => Cut::Ends {
                rect: DIVIDER_ART,
                left: DIVIDER_END,
                right: DIVIDER_END,
            },
            // The slot frame, measured (issue #21): (12,12)-(51,51) of its 64 by 64, a 4-pixel rim
            // round an open middle.
            Part::SlotFrame => Cut::Piece { rect: SLOT_ART },
            // One socket of the bag's grid, measured (issue #27): from the middle of one divider to
            // the next, so the tiles join edge to edge.
            Part::BagSocket => Cut::Piece { rect: BAG_SOCKET_ART },
        }
    }

    /// The client draws it added to what is under it (`alphaMode="ADD"`): black where nothing
    /// lights, and opaque. Bevy's UI only blends over, so [`compose_additive`] turns its brightness
    /// into its alpha when it arrives.
    pub fn additive(self) -> bool {
        matches!(
            self,
            Part::ButtonHighlight
                | Part::CheckHighlight
                | Part::ListHighlight
                | Part::NeedHighlight
                | Part::GreedHighlight
                | Part::PassHighlight
                | Part::BigHighlight
                | Part::BigGlow
                | Part::ItemHover
                | Part::ItemPicked
                | Part::CastSpark
                | Part::CloseHighlight
        )
    }

    /// The client tints it (`SetVertexColor`), so a frame wearing it as [`Skin::Art`] has its flat
    /// colour turned into the picture's tint, as a status bar's is: the name band by reaction, the
    /// debuff frame by debuff type (issue #36).
    pub fn tinted(self) -> bool {
        matches!(
            self,
            Part::TargetNameBackground | Part::DebuffBorder | Part::ChatBackground
        )
    }

    fn flipped(self) -> bool {
        matches!(self, Part::TabActive | Part::TabInactive)
    }
}

/// The glue big button's face in its 256 by 64 files: the union of the up and down faces.
pub const BIG_FACE: Rect = Rect {
    min: Vec2::new(50.0, 16.0),
    max: Vec2::new(206.0, 49.0),
};

/// The size of the glue big button's files, which its glow and highlight are drawn whole from.
pub const BIG_FILE: Vec2 = Vec2::new(256.0, 64.0);

/// The drawn part of `UI-DialogBox-Header`'s 256 by 64, and the width of each ornamented end.
pub const HEADER_ART: Rect = Rect {
    min: Vec2::new(58.0, 0.0),
    max: Vec2::new(197.0, 40.0),
};
pub const HEADER_END: f32 = 14.0;

/// The drawn bar of `UI-DialogBox-Divider`'s 256 by 32, and the width of each end cap (issue #21).
pub const DIVIDER_ART: Rect = Rect {
    min: Vec2::new(0.0, 0.0),
    max: Vec2::new(193.0, 16.0),
};
pub const DIVIDER_END: f32 = 5.0;
/// The size of `UI-DialogBox-Divider`.
#[cfg(test)]
pub const DIVIDER_FILE: Vec2 = Vec2::new(256.0, 32.0);

/// The frame in `UI-Quickslot2`'s 64 by 64: its rim is [`SLOT_RIM`] of its 39 pixels (issue #21).
pub const SLOT_ART: Rect = Rect {
    min: Vec2::new(12.0, 12.0),
    max: Vec2::new(51.0, 51.0),
};
/// The inside of `UI-EmptySlot-Disabled`'s own frame, in its 64 by 64 (issue #26).
pub const EMPTY_SLOT_ART: Rect = Rect {
    min: Vec2::new(12.0, 12.0),
    max: Vec2::new(52.0, 52.0),
};

/// One socket of `UI-Bag-4x4`'s 256 by 256 grid (issue #27): the dividers between its sockets are
/// centred on columns 121, 163 and 205 and on rows 87, 128 and 169 (measured), so a socket's pitch is
/// 42 across and 41 down, and a tile from one divider's middle to the next repeats without a seam.
pub const BAG_SOCKET_ART: Rect = Rect {
    min: Vec2::new(121.0, 87.0),
    max: Vec2::new(163.0, 128.0),
};

/// The target frame in `UI-TargetingFrame`'s (and `-Elite`'s) 256 by 128 (issue #36).
pub const TARGET_FRAME_ART: Rect = Rect {
    min: Vec2::new(24.0, 0.0),
    max: Vec2::new(256.0, 100.0),
};
/// `UI-CastingBar-Border`, all of its 256 by 64, and each end kept whole when it is fitted to a bar:
/// measured, the drawn end cap runs to x 37 from the left (and from the right), the rest a plain run.
pub const CAST_BORDER_ART: Rect = Rect {
    min: Vec2::new(0.0, 0.0),
    max: Vec2::new(256.0, 64.0),
};
pub const CAST_BORDER_END: f32 = 40.0;
/// The debuff frame in `UI-Debuff-Overlays`'s 128 by 64 (issue #36).
pub const DEBUFF_BORDER_ART: Rect = Rect {
    min: Vec2::new(38.0, 0.0),
    max: Vec2::new(73.0, 33.0),
};

/// `ChatFrameTab`'s 64 by 32, and the width of each end (issue #37).
pub const CHAT_TAB_ART: Rect = Rect {
    min: Vec2::new(0.0, 0.0),
    max: Vec2::new(64.0, 32.0),
};
pub const CHAT_TAB_END: f32 = 16.0;

/// `Common-Input-Border`'s drawn 128 by 20 of its 128 by 32, and each end's width (issue #37).
pub const INPUT_BORDER_ART: Rect = Rect {
    min: Vec2::new(0.0, 0.0),
    max: Vec2::new(128.0, 20.0),
};
pub const INPUT_BORDER_END: f32 = 8.0;

/// `MiniMap-TrackingBorder`'s ring in its 64 by 64 (issue #37).
pub const TRACKING_RING_ART: Rect = Rect {
    min: Vec2::new(0.0, 0.0),
    max: Vec2::new(38.0, 38.0),
};

/// The size of `UI-Quickslot2`.
#[cfg(test)]
pub const SLOT_FILE: Vec2 = Vec2::new(64.0, 64.0);
/// The slot frame's rim, in the file's pixels.
#[cfg(test)]
pub const SLOT_RIM: f32 = 4.0;

/// How a part becomes an [`ImageNode`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cut {
    /// A piece of the file, its ends kept and its middle stretched.
    Ends { rect: Rect, left: f32, right: f32 },
    /// All of the file, stretched.
    Whole,
    /// A piece of the file, stretched.
    Piece { rect: Rect },
    /// An eight-cell border strip, `edge` logical pixels wide on screen, around `fill`.
    Backdrop { edge: f32, fill: Color },
}

/// Where a part stands.
#[derive(Clone, Debug)]
enum State {
    Loading(Handle<Image>),
    /// The image to draw, and for a backdrop its cell in the file's pixels and how far that is
    /// scaled on screen.
    Ready {
        image: Handle<Image>,
        cell: f32,
        scale: f32,
        /// The file's size in pixels, for a crop by share ([`Coin`]).
        size: Vec2,
    },
    /// The flat theme stays.
    Missing,
}

/// The client's frame textures, as far as they have come. Only a renderer that reads the client puts
/// one in; without it every frame keeps the flat theme.
#[derive(Resource, Debug)]
pub struct UiSkin {
    parts: BTreeMap<Part, State>,
}

impl UiSkin {
    /// Asks `load` for each part's file; a part it has no handle for stays flat.
    pub fn load(mut load: impl FnMut(&str) -> Option<Handle<Image>>) -> Self {
        let parts = Part::ALL
            .into_iter()
            .map(|part| {
                let state = load(part.file()).map_or(State::Missing, State::Loading);
                (part, state)
            })
            .collect();
        Self { parts }
    }

    /// Every part has arrived or failed.
    pub fn settled(&self) -> bool {
        !self
            .parts
            .values()
            .any(|state| matches!(state, State::Loading(_)))
    }

    /// The parts that will be drawn, for a test and the diagnostics.
    pub fn ready(&self) -> Vec<Part> {
        self.parts
            .iter()
            .filter(|(_, state)| matches!(state, State::Ready { .. }))
            .map(|(part, _)| *part)
            .collect()
    }

    /// The part as an image to draw, once it is in.
    pub(crate) fn image(&self, part: Part) -> Option<ImageNode> {
        let State::Ready {
            image, cell, scale, ..
        } = self.parts.get(&part)?
        else {
            return None;
        };
        let mut node = ImageNode::new(image.clone());
        node.flip_y = part.flipped();
        match part.cut() {
            Cut::Ends { rect, left, right } => {
                node.rect = Some(rect);
                node.image_mode = NodeImageMode::Sliced(TextureSlicer {
                    border: BorderRect {
                        min_inset: Vec2::new(left, 0.0),
                        max_inset: Vec2::new(right, 0.0),
                    },
                    center_scale_mode: SliceScaleMode::Stretch,
                    sides_scale_mode: SliceScaleMode::Stretch,
                    max_corner_scale: 1.0,
                });
            }
            Cut::Whole => node.image_mode = NodeImageMode::Stretch,
            Cut::Piece { rect } => {
                node.rect = Some(rect);
                node.image_mode = NodeImageMode::Stretch;
            }
            Cut::Backdrop { .. } => {
                node.image_mode = NodeImageMode::Sliced(TextureSlicer {
                    border: BorderRect::all(*cell),
                    center_scale_mode: SliceScaleMode::Stretch,
                    sides_scale_mode: SliceScaleMode::Stretch,
                    max_corner_scale: *scale,
                });
            }
        }
        Some(node)
    }

    /// One coin, cropped from `UI-MoneyIcons` once it is in.
    pub(crate) fn coin(&self, coin: Coin) -> Option<ImageNode> {
        let State::Ready { image, size, .. } = self.parts.get(&Part::Coins)? else {
            return None;
        };
        let (from, to) = coin.span();
        let mut node = ImageNode::new(image.clone());
        node.rect = Some(Rect::new(size.x * from, 0.0, size.x * to, size.y));
        node.image_mode = NodeImageMode::Stretch;
        Some(node)
    }
}

/// Marks a frame [`dress_frames`] has dressed.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dressed;

/// Takes each part as it arrives: a backdrop strip is composed, anything else drawn as it is. Reads
/// the pixels the frame they arrive (the module's comment says why).
pub(crate) fn prepare_skin(
    mut skin: ResMut<UiSkin>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    if skin.settled() {
        return;
    }
    for (part, state) in &mut skin.parts {
        let State::Loading(handle) = state else {
            continue;
        };
        if server
            .get_load_state(handle.id())
            .is_some_and(|load| load.is_failed())
        {
            warn!(
                "{} failed to load; its frames keep the flat theme",
                part.file()
            );
            *state = State::Missing;
            continue;
        }
        let Some(image) = images.get(handle.id()) else {
            continue;
        };
        let strip = strip_of(image);
        let size = image.size_f32();
        *state = match part.cut() {
            Cut::Backdrop { edge, fill } => match strip {
                Some(strip) => {
                    let composed = compose_backdrop(&strip, fill.to_srgba().to_u8_array());
                    let cell = composed.edge as f32;
                    State::Ready {
                        image: images.add(composed.into_image()),
                        cell,
                        scale: edge / cell,
                        size,
                    }
                }
                None => {
                    warn!(
                        "{} is not an eight-cell border strip; its frames keep the flat theme",
                        part.file()
                    );
                    State::Missing
                }
            },
            _ if part.additive() => match pixels_of(image) {
                Some(pixels) => State::Ready {
                    image: images.add(image_of(compose_additive(&pixels))),
                    cell: 0.0,
                    scale: 1.0,
                    size,
                },
                None => {
                    warn!(
                        "{} is not in four bytes a pixel; its frames keep the flat theme",
                        part.file()
                    );
                    State::Missing
                }
            },
            _ => State::Ready {
                image: handle.clone(),
                cell: 0.0,
                scale: 1.0,
                size,
            },
        };
    }
}

/// Dresses each frame whose part is ready, and only once.
#[allow(
    clippy::type_complexity,
    reason = "a system's query, read where it is written"
)]
pub(crate) fn dress_frames(
    mut commands: Commands,
    skin: Res<UiSkin>,
    mut frames: Query<
        (
            Entity,
            &Skin,
            Option<&mut BackgroundColor>,
            Option<&mut BorderColor>,
            Has<OpaqueFill>,
        ),
        Without<Dressed>,
    >,
) {
    for (entity, worn, background, border, opaque) in &mut frames {
        let part = match worn {
            Skin::Coin(coin) => {
                if let Some(image) = skin.coin(*coin) {
                    commands.entity(entity).try_insert((image, Dressed));
                }
                continue;
            }
            Skin::Dialog => Part::DialogBorder,
            Skin::Tooltip => Part::TooltipBorder,
            Skin::Tip => Part::TipBorder,
            Skin::Button => Part::ButtonUp,
            Skin::StatusBar => Part::StatusBar,
            Skin::Roll(face) => face.parts()[0],
            Skin::Window => Part::WindowBorder,
            Skin::WindowBackground => Part::DialogBackground,
            Skin::WindowHeader => Part::DialogHeader,
            Skin::CheckBox => Part::CheckUp,
            Skin::BigButton => Part::BigUp,
            Skin::CancelBox => Part::PassUp,
            Skin::EditButton => Part::EditUp,
            Skin::Close => Part::CloseUp,
            Skin::Art(part) => *part,
        };
        let Some(mut image) = skin.image(part) else {
            continue;
        };
        if let Some(mut background) = background {
            // A bar's colour is what its fill is tinted, and so is a tinted part's (issue #36).
            if *worn == Skin::StatusBar || matches!(worn, Skin::Art(art) if art.tinted()) {
                image.color = background.0;
            }
            // An opaque window's fill stands on a solid backing (issue #27); any other on nothing.
            background.0 = if opaque {
                theme::WINDOW_SOLID
            } else {
                theme::TRANSPARENT
            };
        }
        if let Some(mut border) = border {
            *border = BorderColor::all(theme::TRANSPARENT);
        }
        // A frame can go the same frame it is dressed (the HUD remakes an aura's icon).
        commands.entity(entity).try_insert((image, Dressed));
    }
}

/// A dressed button's face for how it stands: the part, and its tint. `None` keeps what it has.
pub(crate) fn button_face(
    skin: &UiSkin,
    interaction: Interaction,
    disabled: bool,
    selected: bool,
    tab: bool,
) -> Option<ImageNode> {
    let hovered = interaction == Interaction::Hovered && !disabled;
    let part = match (tab, disabled, interaction, selected) {
        (true, _, _, true) => Part::TabActive,
        (true, _, _, false) => Part::TabInactive,
        (false, true, _, _) => Part::ButtonDisabled,
        (false, false, Interaction::Pressed, _) | (false, false, _, true) => Part::ButtonDown,
        (false, false, _, false) => Part::ButtonUp,
    };
    let mut image = skin.image(part)?;
    image.color = if hovered {
        theme::SKIN_FACE_HOVER
    } else {
        theme::SKIN_FACE
    };
    Some(image)
}

/// A dressed close button's face (issue #37): `UIPanelCloseButton`'s down file while pressed, its
/// up file otherwise, greyed when disabled. Its highlight is the hover layer's (`show_highlights`).
pub(crate) fn close_face(
    skin: &UiSkin,
    interaction: Interaction,
    disabled: bool,
) -> Option<ImageNode> {
    let pressed = interaction == Interaction::Pressed && !disabled;
    let mut image = skin.image(if pressed {
        Part::CloseDown
    } else {
        Part::CloseUp
    })?;
    image.color = if disabled {
        theme::SKIN_FACE_DISABLED
    } else {
        theme::SKIN_PICTURE
    };
    Some(image)
}

/// A dressed roll button's picture for how it stands, and the highlight over it while the pointer is
/// on it, as the client draws them: down while pressed and while it is the picked answer, up
/// otherwise, greyed when disabled. `None` keeps what it has; a highlight not in yet is left off.
pub(crate) fn roll_face(
    skin: &UiSkin,
    face: RollFace,
    interaction: Interaction,
    disabled: bool,
    selected: bool,
) -> Option<(ImageNode, Option<ImageNode>)> {
    let [up, down, highlight] = face.parts();
    let part = match (disabled, interaction, selected) {
        (true, _, _) => up,
        (false, Interaction::Pressed, _) | (false, _, true) => down,
        (false, _, false) => up,
    };
    let mut image = skin.image(part)?;
    image.color = if disabled {
        theme::SKIN_FACE_DISABLED
    } else {
        theme::SKIN_PICTURE
    };
    let lit = (interaction == Interaction::Hovered && !disabled)
        .then(|| skin.image(highlight))
        .flatten();
    Some((image, lit))
}

/// A dressed check box's look for how it stands: its box, down while pressed and greyed when
/// disabled; the client's check over it while checked; its highlight under the pointer. `None` keeps
/// what it has; a mark or highlight not in yet is left off.
pub(crate) fn check_face(
    skin: &UiSkin,
    down: bool,
    hovered: bool,
    disabled: bool,
    checked: bool,
) -> Option<(ImageNode, Option<ImageNode>, Option<ImageNode>)> {
    let part = if down && !disabled {
        Part::CheckDown
    } else {
        Part::CheckUp
    };
    let tint = if disabled {
        theme::SKIN_FACE_DISABLED
    } else {
        theme::SKIN_PICTURE
    };
    let mut image = skin.image(part)?;
    image.color = tint;
    let mark = checked
        .then(|| skin.image(Part::CheckMark))
        .flatten()
        .map(|mut mark| {
            mark.color = tint;
            mark
        });
    let lit = (hovered && !disabled)
        .then(|| skin.image(Part::CheckHighlight))
        .flatten();
    Some((image, mark, lit))
}

/// A dressed edit button's face for how it stands (issue #21): the note button's up file, darker
/// while pressed, or its disabled file when it cannot be pressed. `None` keeps what it has.
pub(crate) fn edit_face(skin: &UiSkin, pressed: bool, disabled: bool) -> Option<ImageNode> {
    // Without its disabled file, the up file greyed.
    let (mut image, tint) = match (disabled, skin.image(Part::EditDisabled)) {
        (true, Some(image)) => (image, theme::SKIN_PICTURE),
        (true, None) => (skin.image(Part::EditUp)?, theme::SKIN_FACE_DISABLED),
        (false, _) if pressed => (skin.image(Part::EditUp)?, theme::SKIN_FACE),
        (false, _) => (skin.image(Part::EditUp)?, theme::SKIN_PICTURE),
    };
    image.color = tint;
    Some(image)
}

/// A dressed big button's look for how it stands: up or down, greyed when disabled, its highlight
/// under the pointer, and its glow while it can be pressed (the caller pulses the glow's alpha).
pub(crate) fn big_face(
    skin: &UiSkin,
    down: bool,
    hovered: bool,
    disabled: bool,
) -> Option<(ImageNode, Option<ImageNode>, Option<ImageNode>)> {
    let part = if down && !disabled {
        Part::BigDown
    } else {
        Part::BigUp
    };
    let mut image = skin.image(part)?;
    image.color = if disabled {
        theme::SKIN_FACE_DISABLED
    } else {
        theme::SKIN_PICTURE
    };
    let lit = (hovered && !disabled)
        .then(|| skin.image(Part::BigHighlight))
        .flatten();
    let glow = (!disabled).then(|| skin.image(Part::BigGlow)).flatten();
    Some((image, lit, glow))
}

/// Dressed buttons follow their state with a face, as flat ones do with a colour (`style_buttons`).
#[allow(
    clippy::type_complexity,
    reason = "a system's query, read where it is written"
)]
pub(crate) fn style_dressed_buttons(
    skin: Res<UiSkin>,
    mut buttons: Query<
        (
            &Interaction,
            Has<Disabled>,
            &UiButton,
            Has<TabButton>,
            Has<BottomTab>,
            &mut ImageNode,
            &mut BackgroundColor,
            &Skin,
        ),
        With<Dressed>,
    >,
) {
    for (interaction, disabled, button, tab, bottom, mut image, mut background, worn) in
        &mut buttons
    {
        // A check box and a big button have their own faces (`pieces.rs`).
        let interaction = button.shown(*interaction);
        let face = match worn {
            Skin::Button => button_face(&skin, interaction, disabled, button.selected, tab),
            Skin::Close => close_face(&skin, interaction, disabled),
            _ => continue,
        };
        background.set_if_neq(BackgroundColor(theme::TRANSPARENT));
        let Some(mut face) = face else {
            continue;
        };
        // The character frame's tab art hangs down as drawn; it is turned over for a row on top.
        if bottom {
            face.flip_y = false;
        }
        if image.image != face.image
            || image.color != face.color
            || image.rect != face.rect
            || image.flip_y != face.flip_y
        {
            *image = face;
        }
    }
}

/// An image's pixels as straight sRGB bytes, a row at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Pixels {
    fn at(&self, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[at],
            self.rgba[at + 1],
            self.rgba[at + 2],
            self.rgba[at + 3],
        ]
    }
}

/// An image's pixels, if they are four bytes each.
fn pixels_of(image: &Image) -> Option<Pixels> {
    let size = image.size();
    let rgba = image.data.as_ref()?;
    let four = matches!(
        image.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
    );
    (four && rgba.len() == (size.x * size.y * 4) as usize).then(|| Pixels {
        width: size.x,
        height: size.y,
        rgba: rgba.clone(),
    })
}

/// Additive art made into art drawn over: each pixel's brightest channel becomes its alpha (times
/// the alpha it had), and its colour is brightened to match, so black goes and a glow keeps its hue.
/// Over a dark frame it looks much as the client's added light does.
pub fn compose_additive(art: &Pixels) -> Pixels {
    let rgba = art
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|px| {
            let peak = u32::from(px[0].max(px[1]).max(px[2]));
            if peak == 0 {
                return [0, 0, 0, 0];
            }
            let lift = |c: u8| (u32::from(c) * 255 / peak) as u8;
            let alpha = (peak * u32::from(px[3]) / 255) as u8;
            [lift(px[0]), lift(px[1]), lift(px[2]), alpha]
        })
        .collect();
    Pixels {
        width: art.width,
        height: art.height,
        rgba,
    }
}

fn image_of(pixels: Pixels) -> Image {
    Image::new(
        Extent3d {
            width: pixels.width,
            height: pixels.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels.rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// The strip's pixels, if it is one: eight square cells side by side, in four bytes a pixel.
fn strip_of(image: &Image) -> Option<Pixels> {
    let size = image.size();
    let rgba = image.data.as_ref()?;
    let four = matches!(
        image.texture_descriptor.format,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
    );
    (four && size.y > 0 && size.x == size.y * 8 && rgba.len() == (size.x * size.y * 4) as usize)
        .then(|| Pixels {
            width: size.x,
            height: size.y,
            rgba: rgba.clone(),
        })
}

/// A border strip made into a nine-slice image: corners `edge` square, sides and centre one pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Composed {
    pub edge: u32,
    pub pixels: Pixels,
}

impl Composed {
    fn into_image(self) -> Image {
        image_of(self.pixels)
    }
}

/// Cells of a backdrop strip, in the client's order.
const LEFT: u32 = 0;
const RIGHT: u32 = 1;
const TOP: u32 = 2;
const BOTTOM: u32 = 3;
const TOP_LEFT: u32 = 4;
const TOP_RIGHT: u32 = 5;
const BOTTOM_LEFT: u32 = 6;
const BOTTOM_RIGHT: u32 = 7;

/// `strip`'s border around a centre of `fill`, `2 * edge + 1` pixels square, where `edge` is the
/// strip's height. The client's edges do not change along their length, so a one-pixel side
/// stretches to any length as the client's tiling would draw it. The fill reaches the frame's outer
/// edge under the border, which the client insets a little; the border's dark outer rim covers that.
pub fn compose_backdrop(strip: &Pixels, fill: [u8; 4]) -> Composed {
    let edge = strip.height;
    let size = 2 * edge + 1;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let over = border_pixel(strip, edge, x, y);
            rgba.extend_from_slice(&over_fill(over, fill, x, y, edge, size));
        }
    }
    Composed {
        edge,
        pixels: Pixels {
            width: size,
            height: size,
            rgba,
        },
    }
}

/// The fill shows only inside the border's outer rim: the client's backdrops are inset from it.
fn over_fill(
    over: Option<[u8; 4]>,
    fill: [u8; 4],
    x: u32,
    y: u32,
    edge: u32,
    size: u32,
) -> [u8; 4] {
    let inset = edge / 4;
    let inside = x >= inset && y >= inset && x < size - inset && y < size - inset;
    let under = if inside { fill } else { [0, 0, 0, 0] };
    match over {
        Some(top) => blend(top, under),
        None => under,
    }
}

/// `top` over `under`, straight alpha.
fn blend(top: [u8; 4], under: [u8; 4]) -> [u8; 4] {
    let ta = u32::from(top[3]);
    let ua = u32::from(under[3]) * (255 - ta) / 255;
    let alpha = ta + ua;
    if alpha == 0 {
        return [0, 0, 0, 0];
    }
    let mix = |t: u8, u: u8| ((u32::from(t) * ta + u32::from(u) * ua) / alpha) as u8;
    [
        mix(top[0], under[0]),
        mix(top[1], under[1]),
        mix(top[2], under[2]),
        alpha as u8,
    ]
}

/// The border's pixel at `(x, y)` of the composed image, or `None` in the centre.
fn border_pixel(strip: &Pixels, edge: u32, x: u32, y: u32) -> Option<[u8; 4]> {
    let far = edge + 1;
    let column = if x < edge {
        0
    } else if x < far {
        1
    } else {
        2
    };
    let row = if y < edge {
        0
    } else if y < far {
        1
    } else {
        2
    };
    // Within a corner or edge cell.
    let cx = if column == 2 {
        x - far
    } else {
        x.min(edge - 1)
    };
    let cy = if row == 2 { y - far } else { y.min(edge - 1) };
    let cell = |index: u32, sx: u32, sy: u32| strip.at(index * edge + sx, sy);
    match (column, row) {
        (0, 0) => Some(cell(TOP_LEFT, cx, cy)),
        (2, 0) => Some(cell(TOP_RIGHT, cx, cy)),
        (0, 2) => Some(cell(BOTTOM_LEFT, cx, cy)),
        (2, 2) => Some(cell(BOTTOM_RIGHT, cx, cy)),
        // The sides are one pixel long: the middle row of their cells.
        (0, 1) => Some(cell(LEFT, cx, edge / 2)),
        (2, 1) => Some(cell(RIGHT, cx, edge / 2)),
        // Stored a quarter turn anticlockwise: the cell's left column is the edge's top row.
        (1, 0) => Some(cell(TOP, cy, edge / 2)),
        (1, 2) => Some(cell(BOTTOM, cy, edge / 2)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A strip whose every cell is its own colour, with an opaque line on the outer side of each edge
    /// cell, as the client's are drawn: left on the left, right on the right, and top and bottom on
    /// the left and right of theirs, being turned.
    fn strip(edge: u32) -> Pixels {
        let mut rgba = Vec::new();
        for y in 0..edge {
            for x in 0..edge * 8 {
                let (cell, cx) = (x / edge, x % edge);
                let line = match cell {
                    LEFT | TOP => cx == 0,
                    RIGHT | BOTTOM => cx == edge - 1,
                    _ => false,
                };
                let shade = (cell * 30) as u8;
                rgba.extend_from_slice(&[shade, if line { 255 } else { 0 }, y as u8, 255]);
            }
        }
        Pixels {
            width: edge * 8,
            height: edge,
            rgba,
        }
    }

    // The composed image is the strip's cells in their places, the turned ones turned back.
    #[test]
    fn a_strip_composes_into_a_nine_slice() {
        let edge = 4;
        let composed = compose_backdrop(&strip(edge), [9, 9, 9, 255]);
        let size = 2 * edge + 1;
        assert_eq!(composed.edge, edge);
        assert_eq!(
            (composed.pixels.width, composed.pixels.height),
            (size, size)
        );
        let at = |x, y| composed.pixels.at(x, y);
        // Corners, each its own cell.
        assert_eq!(at(0, 0)[0], (TOP_LEFT * 30) as u8);
        assert_eq!(at(size - 1, 0)[0], (TOP_RIGHT * 30) as u8);
        assert_eq!(at(0, size - 1)[0], (BOTTOM_LEFT * 30) as u8);
        assert_eq!(at(size - 1, size - 1)[0], (BOTTOM_RIGHT * 30) as u8);
        // Each edge's line is on the frame's outside.
        assert_eq!(at(0, edge)[..2], [(LEFT * 30) as u8, 255]);
        assert_eq!(at(size - 1, edge)[..2], [(RIGHT * 30) as u8, 255]);
        assert_eq!(at(edge, 0)[..2], [(TOP * 30) as u8, 255]);
        assert_eq!(at(edge, size - 1)[..2], [(BOTTOM * 30) as u8, 255]);
        assert_eq!(at(edge, 1)[1], 0, "the top's line is one row");
        // The middle is the fill.
        assert_eq!(at(edge, edge), [9, 9, 9, 255]);
    }

    // The fill shows through a see-through border, and not outside its rim.
    #[test]
    fn the_fill_sits_under_the_border() {
        let edge = 8;
        let mut clear = strip(edge);
        for alpha in clear.rgba.iter_mut().skip(3).step_by(4) {
            *alpha = 0;
        }
        let composed = compose_backdrop(&clear, [10, 20, 30, 200]);
        assert_eq!(composed.pixels.at(0, 0), [0, 0, 0, 0]);
        assert_eq!(composed.pixels.at(edge / 4, edge / 4), [10, 20, 30, 200]);
        assert_eq!(composed.pixels.at(edge, edge), [10, 20, 30, 200]);
    }

    // [PRES-060] issue #9: the hover window's border is filled opaque; cards keep the client's fill.
    #[test]
    fn the_hover_windows_fill_is_opaque() {
        let Cut::Backdrop { fill, .. } = Part::TipBorder.cut() else {
            panic!("a backdrop");
        };
        assert_eq!(fill.alpha(), 1.0);
        assert_eq!(Part::TipBorder.file(), Part::TooltipBorder.file());
        let Cut::Backdrop { fill, .. } = Part::TooltipBorder.cut() else {
            panic!("a backdrop");
        };
        assert!(fill.alpha() < 1.0);
    }

    // [PRES-060] issue #23: the rounded rim is the tooltip's edge, nine-sliced round nothing, so it
    // stays sharp at any size and covers nothing it lies over.
    #[test]
    fn round_rim_is_the_tooltip_edge_around_nothing() {
        assert_eq!(Part::RoundRim.file(), Part::TooltipBorder.file());
        assert!(matches!(
            Part::RoundRim.cut(),
            Cut::Backdrop { edge, fill } if fill == theme::TRANSPARENT && edge == theme::SKIN_TOOLTIP_EDGE
        ));
        assert!(Part::ALL.contains(&Part::RoundRim));
        assert!(!Part::RoundRim.additive());
    }

    // [PRES-060] issue #20: additive art loses its black, and keeps its hue as its brightness.
    #[test]
    fn additive_art_turns_its_brightness_into_alpha() {
        let art = Pixels {
            width: 2,
            height: 1,
            rgba: vec![0, 0, 0, 255, 200, 100, 0, 255],
        };
        let over = compose_additive(&art);
        assert_eq!(over.at(0, 0)[3], 0);
        assert_eq!(over.at(1, 0), [255, 127, 0, 200]);
        assert!(Part::BigGlow.additive() && Part::ButtonHighlight.additive());
        assert!(!Part::BigUp.additive() && !Part::DialogHeader.additive());
    }

    // [PRES-060] issue #20: the cuts are the art's measured extents, inside the 256 by 64 files.
    // Measured from the exported files' alpha: the header draws (58,0)-(197,40), its ends 14 wide
    // (the stone starts at column 72 and ends at 183); the big button's up face (50,16)-(205,48),
    // its down face (51,17)-(206,49).
    #[test]
    fn the_header_and_big_button_cut_their_measured_art() {
        let Cut::Ends { rect, left, right } = Part::DialogHeader.cut() else {
            panic!("a banner with ends");
        };
        assert_eq!(rect, Rect::new(58.0, 0.0, 197.0, 40.0));
        assert_eq!((left, right), (14.0, 14.0));
        for part in [Part::BigUp, Part::BigDown] {
            assert_eq!(
                part.cut(),
                Cut::Piece {
                    rect: Rect::new(50.0, 16.0, 206.0, 49.0)
                }
            );
        }
        let file = Rect::from_corners(Vec2::ZERO, BIG_FILE);
        for rect in [HEADER_ART, BIG_FACE] {
            assert_eq!(file.intersect(rect), rect);
        }
        assert_eq!(Part::BigGlow.cut(), Cut::Whole);
    }

    // [PRES-060] issue #21: the divider, slot frame and note button cut what was measured in the
    // client's files: the divider 256 by 32 (its bar 193 by 16, end caps 5 wide), Quickslot2 64 by
    // 64 (its frame (12,12)-(51,51), a 4-pixel rim), PublicNote 16 by 16 drawn whole. The gold border
    // is an eight-cell strip like the dialog border's, 256 by 32.
    #[test]
    fn the_issue_21_parts_cut_their_measured_art() {
        let Cut::Ends { rect, left, right } = Part::DialogDivider.cut() else {
            panic!("a bar with ends");
        };
        assert_eq!(rect, Rect::new(0.0, 0.0, 193.0, 16.0));
        assert_eq!((left, right), (5.0, 5.0));
        assert!(left + right < rect.width());
        let divider = Rect::from_corners(Vec2::ZERO, DIVIDER_FILE);
        assert_eq!(divider.intersect(DIVIDER_ART), DIVIDER_ART);
        assert_eq!(Part::SlotFrame.cut(), Cut::Piece { rect: SLOT_ART });
        let slot = Rect::from_corners(Vec2::ZERO, SLOT_FILE);
        assert_eq!(slot.intersect(SLOT_ART), SLOT_ART);
        assert!(2.0 * SLOT_RIM < SLOT_ART.width());
        assert_eq!(theme::SLOT_FRAME_PAD, SLOT_RIM / SLOT_ART.width());
        assert_eq!(Part::EditUp.cut(), Cut::Whole);
        assert_eq!(Part::EditDisabled.cut(), Cut::Whole);
        assert!(matches!(
            Part::GoldBorder.cut(),
            Cut::Backdrop { fill, .. } if fill == theme::TRANSPARENT
        ));
        assert_eq!(Part::GoldBackground.cut(), Cut::Whole);
        for part in [
            Part::DialogDivider,
            Part::GoldBorder,
            Part::GoldBackground,
            Part::SlotFrame,
            Part::EditUp,
            Part::EditDisabled,
        ] {
            assert!(Part::ALL.contains(&part));
            assert!(!part.additive());
        }
    }

    // [PRES-128] [PRES-060] issue #36: the Native HUD's art is cut as FrameXML cuts it, the spark is
    // added, and only the name band and the debuff frame take a tint.
    #[test]
    fn the_native_parts_are_cut_as_the_client_cuts_them() {
        // `TexCoords left="0.09375" right="1.0" top="0" bottom="0.78125"` of 256 by 128.
        let target = Rect::new(0.09375 * 256.0, 0.0, 256.0, 0.78125 * 128.0);
        assert_eq!(TARGET_FRAME_ART, target);
        // The client's `TargetFrame` is 232 by 100 (the Native HUD no longer draws it, issue #36 round 4).
        assert_eq!(target.size(), Vec2::new(232.0, 100.0));
        for part in [Part::TargetFrame, Part::TargetFrameElite] {
            assert_eq!(part.cut(), Cut::Piece { rect: target });
        }
        // `TexCoords left="0.296875" right="0.5703125" top="0" bottom="0.515625"` of 128 by 64.
        let debuff = Rect::new(0.296875 * 128.0, 0.0, 0.5703125 * 128.0, 0.515625 * 64.0);
        assert_eq!(Part::DebuffBorder.cut(), Cut::Piece { rect: debuff });
        for part in [
            Part::PartyFrame,
            Part::TargetNameBackground,
            Part::CastSpark,
        ] {
            assert_eq!(part.cut(), Cut::Whole, "{part:?}");
        }
        // The cast border keeps its two end caps when fitted to a narrower bar (I36.4).
        assert_eq!(
            Part::CastBorder.cut(),
            Cut::Ends {
                rect: Rect::new(0.0, 0.0, 256.0, 64.0),
                left: 40.0,
                right: 40.0
            }
        );
        let additive: Vec<_> = Part::ALL.into_iter().filter(|p| p.additive()).collect();
        assert!(additive.contains(&Part::CastSpark));
        assert!(!additive.contains(&Part::CastBorder));
        let tinted: Vec<_> = Part::ALL.into_iter().filter(|p| p.tinted()).collect();
        assert_eq!(
            tinted,
            [
                Part::TargetNameBackground,
                Part::DebuffBorder,
                Part::ChatBackground
            ]
        );
    }

    // [PRES-129] issue #37: the chat frame's ground is the whole file, tinted; a chat tab keeps
    // `ChatTabTemplate`'s 16-wide ends of its 64 by 32.
    #[test]
    fn the_chat_parts_are_cut_as_the_client_cuts_them() {
        assert_eq!(Part::ChatBackground.cut(), Cut::Whole);
        assert!(Part::ChatBackground.tinted());
        assert_eq!(
            Part::ChatTab.cut(),
            Cut::Ends {
                rect: Rect::new(0.0, 0.0, 64.0, 32.0),
                left: 0.25 * 64.0,
                right: (1.0 - 0.75) * 64.0
            }
        );
        assert!(!Part::ChatTab.tinted());
    }

    // [PRES-129] issue #37 I37.5: a text field's border keeps `InputBoxTemplate`'s 8-wide ends of
    // the file's top 20 rows; the close button's faces are whole, its highlight additive; the level
    // badge's ring is the file's top-left 38 by 38.
    #[test]
    fn the_other_screens_parts_are_cut_as_the_client_cuts_them() {
        assert_eq!(
            Part::InputBorder.cut(),
            Cut::Ends {
                rect: Rect::new(0.0, 0.0, 128.0, 0.625 * 32.0),
                left: 0.0625 * 128.0,
                right: (1.0 - 0.9375) * 128.0
            }
        );
        for part in [Part::CloseUp, Part::CloseDown, Part::CloseHighlight] {
            assert_eq!(part.cut(), Cut::Whole, "{part:?}");
        }
        assert!(Part::CloseHighlight.additive());
        assert!(!Part::CloseUp.additive() && !Part::CloseDown.additive());
        assert_eq!(
            Part::TrackingRing.cut(),
            Cut::Piece {
                rect: Rect::new(0.0, 0.0, 38.0, 38.0)
            }
        );
    }

    // [PRES-129] issue #37 D1 (a): the loot strip's border is the gold border file at
    // `GroupLootFrameTemplate`'s `EdgeSize` 32 round nothing; its slot, name plate, dragon and corner
    // are whole files, none tinted.
    #[test]
    fn the_loot_strip_parts_are_cut_as_the_template_draws_them() {
        assert_eq!(Part::LootBorder.file(), Part::GoldBorder.file());
        assert_eq!(
            Part::LootBorder.cut(),
            Cut::Backdrop {
                edge: 32.0,
                fill: theme::TRANSPARENT
            }
        );
        for part in [
            Part::LootSlot,
            Part::LootNamePlate,
            Part::GoldDragon,
            Part::GoldCorner,
        ] {
            assert_eq!(part.cut(), Cut::Whole, "{part:?}");
            assert!(!part.tinted() && !part.additive(), "{part:?}");
        }
        assert_eq!(
            Part::LootNamePlate.file(),
            "Interface/MerchantFrame/UI-Merchant-LabelSlots.blp"
        );
    }

    #[test]
    fn opaque_over_anything_is_itself() {
        assert_eq!(blend([1, 2, 3, 255], [9, 9, 9, 255]), [1, 2, 3, 255]);
        assert_eq!(blend([1, 2, 3, 0], [9, 9, 9, 255]), [9, 9, 9, 255]);
        assert_eq!(blend([0, 0, 0, 0], [0, 0, 0, 0]), [0, 0, 0, 0]);
    }

    // A tab is a tab's face, by whether it is the selected one; a button's by its state.
    #[test]
    fn a_dressed_button_shows_how_it_stands() {
        let mut skin = UiSkin {
            parts: BTreeMap::new(),
        };
        for part in Part::ALL {
            let image = Handle::<Image>::Uuid(
                bevy::asset::uuid::Uuid::from_u128(part as u128 + 1),
                default(),
            );
            skin.parts.insert(
                part,
                State::Ready {
                    image,
                    cell: 0.0,
                    scale: 1.0,
                    size: Vec2::new(64.0, 16.0),
                },
            );
        }
        let face = |interaction, disabled, selected, tab| {
            let node = button_face(&skin, interaction, disabled, selected, tab).expect("ready");
            Part::ALL
                .into_iter()
                .find(|part| skin.image(*part).expect("ready").image == node.image)
                .expect("a part")
        };
        use Interaction::{Hovered, None as Idle, Pressed};
        assert_eq!(face(Idle, false, false, false), Part::ButtonUp);
        assert_eq!(face(Hovered, false, false, false), Part::ButtonUp);
        assert_eq!(face(Pressed, false, false, false), Part::ButtonDown);
        assert_eq!(face(Idle, true, false, false), Part::ButtonDisabled);
        assert_eq!(face(Idle, false, true, false), Part::ButtonDown);
        assert_eq!(face(Idle, false, true, true), Part::TabActive);
        assert_eq!(face(Hovered, false, false, true), Part::TabInactive);
        let hovered = button_face(&skin, Hovered, false, false, false).expect("ready");
        assert_eq!(hovered.color, theme::SKIN_FACE_HOVER);
        // A part not in yet keeps the face the button has.
        skin.parts.insert(Part::ButtonDown, State::Missing);
        assert!(button_face(&skin, Pressed, false, false, false).is_none());
    }

    // [PRES-060] Each coin is its quarter of `UI-MoneyIcons`, by the file's size; not in yet, none.
    #[test]
    fn a_coin_is_its_quarter_of_the_money_icons() {
        let mut skin = UiSkin {
            parts: BTreeMap::new(),
        };
        assert!(skin.coin(Coin::Gold).is_none());
        skin.parts.insert(
            Part::Coins,
            State::Ready {
                image: Handle::default(),
                cell: 0.0,
                scale: 1.0,
                size: Vec2::new(64.0, 16.0),
            },
        );
        let rect = |coin| skin.coin(coin).expect("ready").rect.expect("a crop");
        assert_eq!(rect(Coin::Gold), Rect::new(0.0, 0.0, 16.0, 16.0));
        assert_eq!(rect(Coin::Silver), Rect::new(16.0, 0.0, 32.0, 16.0));
        assert_eq!(rect(Coin::Copper), Rect::new(32.0, 0.0, 48.0, 16.0));
    }

    fn all_ready() -> UiSkin {
        let mut skin = UiSkin {
            parts: BTreeMap::new(),
        };
        for part in Part::ALL {
            let image = Handle::<Image>::Uuid(
                bevy::asset::uuid::Uuid::from_u128(part as u128 + 1),
                default(),
            );
            skin.parts.insert(
                part,
                State::Ready {
                    image,
                    cell: 0.0,
                    scale: 1.0,
                    size: Vec2::new(64.0, 16.0),
                },
            );
        }
        skin
    }

    // [PRES-060] issue #12: a roll button is down when pressed or picked, up otherwise, greyed when
    // disabled, and lit by its highlight under the pointer.
    #[test]
    fn a_roll_button_shows_how_it_stands() {
        let mut skin = all_ready();
        let part_of = |skin: &UiSkin, node: &ImageNode| {
            Part::ALL
                .into_iter()
                .find(|part| skin.image(*part).expect("ready").image == node.image)
                .expect("a part")
        };
        use Interaction::{Hovered, None as Idle, Pressed};
        for face in RollFace::ALL {
            let [up, down, highlight] = face.parts();
            let at = |skin: &UiSkin, interaction, disabled, selected| {
                let (image, lit) =
                    roll_face(skin, face, interaction, disabled, selected).expect("ready");
                (
                    part_of(skin, &image),
                    image.color,
                    lit.map(|lit| part_of(skin, &lit)),
                )
            };
            assert_eq!(
                at(&skin, Idle, false, false),
                (up, theme::SKIN_PICTURE, None)
            );
            assert_eq!(
                at(&skin, Idle, false, true),
                (down, theme::SKIN_PICTURE, None)
            );
            assert_eq!(at(&skin, Pressed, false, false).0, down);
            assert_eq!(
                at(&skin, Hovered, false, false),
                (up, theme::SKIN_PICTURE, Some(highlight))
            );
            assert_eq!(
                at(&skin, Hovered, true, true),
                (up, theme::SKIN_FACE_DISABLED, None)
            );
        }
        // Each face is its own file, and a highlight not in yet leaves the picture lit by nothing.
        let files: std::collections::BTreeSet<_> = RollFace::ALL
            .into_iter()
            .flat_map(RollFace::parts)
            .map(Part::file)
            .collect();
        assert_eq!(files.len(), 9);
        skin.parts.insert(Part::NeedHighlight, State::Missing);
        let (_, lit) = roll_face(&skin, RollFace::Need, Hovered, false, false).expect("ready");
        assert!(lit.is_none());
    }
}
