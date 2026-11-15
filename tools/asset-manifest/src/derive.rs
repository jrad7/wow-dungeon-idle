//! The client files the game can ask for, derived from content and the client's own tables and model
//! files (spec 01 §4.7, `[ARCH-070]`, spec 10 `[PRES-091]`), in place of recording a browser's
//! requests. Each rule follows the engine's (the fork's crates at the pinned revision), named beside
//! it, so a file it reads is one the engine reads:
//!
//! - **Startup:** the tables, sky, weather and liquid frames the engine reads before any scene.
//! - **Interiors:** each dungeon's WDT, its WMOs with every group, the textures the groups' batches
//!   use, doodad set 0 and the placement's set, the WMO's skybox; on a tiled map every tile's ADT
//!   with its layer textures, doodads, WMOs and ground clutter.
//! - **Models:** every M2's batch and stage-1 textures, its particle and ribbon textures and its
//!   emitters' child models, as `benilla-assets`' M2 loader asks for them.
//! - **Creatures:** each display's model and `Monster` skins; a humanoid's baked body or composite,
//!   hair, fur, helm and shoulders; held weapons.
//! - **Characters:** 8 races by 2 sexes, every dial content's ranges allow, through the engine's own
//!   composite plan.
//! - **Items:** every wearable item's models and textures, for each race and sex a helm needs.
//! - **Spells:** every content visual's kits (precast, cast, impact, state, channel) with each kit's
//!   beam texture, its missile and its area effect.
//! - **Interface:** content's icons and display art, the class crests and the client's font.
//!
//! A name goes in only if the client has it. What a rule names and the client lacks is reported, as
//! the engine's request for it will fail ([`Derived::absent`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Cursor;
use std::path::Path;

use anyhow::{Context, Result, bail};
use benilla_formats::{
    BlpMipChain, Chain, CharCreateCatalog, CharSections, ChrRaces, CreatureCatalog,
    GroundEffectCatalog, ItemDisplay, ItemDisplayCatalog, NpcAppearance, SpellVisualCatalog,
    WdtFile, WdtReader, WowVersion, adt_to_tile_mesh, blp_bytes_to_mip_chain,
    equip_region_candidates, load_chr_races, load_creature_catalog, load_ground_effect_catalog,
    load_item_display_catalog, load_map_catalog, load_spell_visual_catalog, m2_file_name,
    parse_m2_particle_emitters, parse_m2_render_submeshes, parse_m2_ribbon_emitters,
    parse_wmo_root, wmo_group_submeshes, world_to_tile,
};
use idle_content::ContentDb;
use idle_content::guild::AppearanceRanges;
use idle_content::id::kind;
use idle_content::progression::{ArmorType, SlotKind};

use crate::checked_name;

/// The tables the engine reads at startup: `benilla-world` (`Map`, the five `Light` tables,
/// `GroundEffect*`, `WMOAreaTable`) and `benilla-units`' `UnitTables` with the creature and visual
/// catalogs it loads. Sync reads, so one the export lacks costs no request, but the engine would then
/// run without it.
const STARTUP_TABLES: &[&str] = &[
    "DBFilesClient\\AnimationData.dbc",
    "DBFilesClient\\CharacterFacialHairStyles.dbc",
    "DBFilesClient\\CharBaseInfo.dbc",
    "DBFilesClient\\CharHairGeosets.dbc",
    "DBFilesClient\\CharSections.dbc",
    "DBFilesClient\\CharStartOutfit.dbc",
    "DBFilesClient\\ChrRaces.dbc",
    "DBFilesClient\\CreatureDisplayInfo.dbc",
    "DBFilesClient\\CreatureDisplayInfoExtra.dbc",
    "DBFilesClient\\CreatureModelData.dbc",
    "DBFilesClient\\CreatureSoundData.dbc",
    "DBFilesClient\\GroundEffectDoodad.dbc",
    "DBFilesClient\\GroundEffectTexture.dbc",
    "DBFilesClient\\HelmetGeosetVisData.dbc",
    "DBFilesClient\\ItemDisplayInfo.dbc",
    "DBFilesClient\\Light.dbc",
    "DBFilesClient\\LightFloatBand.dbc",
    "DBFilesClient\\LightIntBand.dbc",
    "DBFilesClient\\LightParams.dbc",
    "DBFilesClient\\LightSkybox.dbc",
    "DBFilesClient\\Map.dbc",
    "DBFilesClient\\NameGen.dbc",
    "DBFilesClient\\SpellChainEffects.dbc",
    "DBFilesClient\\SpellVisual.dbc",
    "DBFilesClient\\SpellVisualEffectName.dbc",
    "DBFilesClient\\SpellVisualKit.dbc",
    "DBFilesClient\\WMOAreaTable.dbc",
    // The locale, on the first localized string (`wow_ini.rs`).
    "Wow.ini",
    // Read whatever the map (`wdl.rs`).
    "World\\Maps\\Azeroth\\Azeroth.wdl",
];

/// The sky (`benilla-world` `sun/setup.rs`) and the weather's sprites, read on the first frame with a
/// camera whatever the weather (`weather/precip`), and water's foam (`water_fx`, `liquid/drift.rs`).
const STARTUP_TEXTURES: &[&str] = &[
    "Textures\\sunCenter.blp",
    "Textures\\sunGlare.blp",
    "Textures\\moon.blp",
    "Textures\\moon02.blp",
    "Textures\\moonglare.blp",
    "Environments\\Stars\\Stars.blp",
    "Environments\\Stars\\Stars2.blp",
    "Textures\\Weather\\raindrop01.blp",
    "Textures\\Weather\\raindropsplash01.blp",
    "Textures\\Weather\\snowflake01.blp",
    "Textures\\Weather\\snowmist01.blp",
    "XTextures\\splash\\splash.blp",
    "XTextures\\splash\\wake.blp",
    "Textures\\waterpoop02.blp",
];

/// The startup models: the star dome, and the cube that stands in for any model that fails
/// (`benilla-assets` `lib.rs`, `ERROR_CUBE`).
const STARTUP_MODELS: &[&str] = &["Environments\\Stars\\Stars.mdx", "Spells\\ErrorCube.mdx"];

/// Each liquid's animation frames, `<dir>\<stem>.<n>.blp` from 1 until the first the client lacks, all
/// read at startup (`benilla-world` `liquid/surface.rs`).
const LIQUIDS: &[(&str, &str)] = &[
    ("river", "lake_a"),
    ("river", "fast_a"),
    ("ocean", "ocean_h"),
    ("lava", "lava"),
    ("slime", "slime"),
];

/// What `idle-render-wenilla` asks for itself (`images.rs`): the class crests and the UI font.
const INTERFACE_FILES: &[&str] = &[
    "Interface\\Glues\\CharacterCreate\\UI-CharacterCreate-Classes.blp",
    "Fonts\\FRIZQT__.TTF",
];

/// What `idle-app` asks the adapter for: the client's frame textures (task 5.4.5, `ui/skin.rs`'s
/// `Part::file`; `idle-app`'s `tests/skin.rs` holds them to `files.txt`).
const FRAME_FILES: &[&str] = &[
    "Interface\\DialogFrame\\UI-DialogBox-Border.blp",
    "Interface\\Tooltips\\UI-Tooltip-Border.blp",
    "Interface\\Buttons\\UI-Panel-Button-Up.blp",
    "Interface\\Buttons\\UI-Panel-Button-Down.blp",
    "Interface\\Buttons\\UI-Panel-Button-Disabled.blp",
    "Interface\\PaperDollInfoFrame\\UI-Character-ActiveTab.blp",
    "Interface\\PaperDollInfoFrame\\UI-Character-InActiveTab.blp",
    "Interface\\TargetingFrame\\UI-StatusBar.blp",
    // The boss loot pop-up's Need, Greed and Pass (issue #12).
    "Interface\\Buttons\\UI-GroupLoot-Dice-Up.blp",
    "Interface\\Buttons\\UI-GroupLoot-Dice-Down.blp",
    "Interface\\Buttons\\UI-GroupLoot-Dice-Highlight.blp",
    "Interface\\Buttons\\UI-GroupLoot-Coin-Up.blp",
    "Interface\\Buttons\\UI-GroupLoot-Coin-Down.blp",
    "Interface\\Buttons\\UI-GroupLoot-Coin-Highlight.blp",
    "Interface\\Buttons\\UI-GroupLoot-Pass-Up.blp",
    "Interface\\Buttons\\UI-GroupLoot-Pass-Down.blp",
    "Interface\\Buttons\\UI-GroupLoot-Pass-Highlight.blp",
    // A random's party slot in the Guild Hall (issue #19).
    "Interface\\CharacterFrame\\TemporaryPortrait.blp",
    // The hub's WoW pieces (issue #19): the dialog window, check box, list highlight, the log-in
    // screen's big button, the faction crests and the coins.
    "Interface\\DialogFrame\\UI-DialogBox-Background.blp",
    "Interface\\DialogFrame\\UI-DialogBox-Header.blp",
    "Interface\\Buttons\\UI-Panel-Button-Highlight.blp",
    "Interface\\Buttons\\UI-CheckBox-Up.blp",
    "Interface\\Buttons\\UI-CheckBox-Down.blp",
    "Interface\\Buttons\\UI-CheckBox-Check.blp",
    "Interface\\Buttons\\UI-CheckBox-Highlight.blp",
    "Interface\\Buttons\\UI-Listbox-Highlight.blp",
    "Interface\\Glues\\Common\\Glues-BigButton-Up.blp",
    "Interface\\Glues\\Common\\Glues-BigButton-Down.blp",
    "Interface\\Glues\\Common\\Glues-BigButton-Highlight.blp",
    "Interface\\Glues\\Common\\Glues-BigButton-Glow.blp",
    "Interface\\TargetingFrame\\UI-PVP-Horde.blp",
    "Interface\\TargetingFrame\\UI-PVP-Alliance.blp",
    "Interface\\MoneyFrame\\UI-MoneyIcons.blp",
    // The Guild Hall's design pass (issue #21): the divider, the gold edge on a party member's row
    // and the gold fill of an empty party plate, the action button's slot frame, and the guild roster's note button as the edit button.
    "Interface\\DialogFrame\\UI-DialogBox-Divider.blp",
    "Interface\\DialogFrame\\UI-DialogBox-Gold-Border.blp",
    "Interface\\DialogFrame\\UI-DialogBox-Gold-Background.blp",
    "Interface\\Buttons\\UI-Quickslot2.blp",
    "Interface\\Buttons\\UI-GuildButton-PublicNote-Up.blp",
    "Interface\\Buttons\\UI-GuildButton-PublicNote-Disabled.blp",
    // The hub's Log out, a Hearthstone-like rune in the window's corner (issue #23).
    "Interface\\Icons\\INV_Misc_Rune_01.blp",
    // An empty party place's role (issue #23): `hall::model::role_icon`.
    "Interface\\Icons\\Ability_Defend.blp",
    "Interface\\Icons\\Spell_Holy_FlashHeal.blp",
    "Interface\\Icons\\INV_Sword_04.blp",
    // The Guild bank's slot filters and Sell all (issue #30): bank::model::SlotGroup::icon and
    // bank::SALE_ICON (INV_Chest_Chain, listed with the filters; INV_Sword_04 is above).
    "Interface\\Icons\\INV_Helmet_03.blp",
    "Interface\\Icons\\INV_Jewelry_Necklace_04.blp",
    "Interface\\Icons\\INV_Shoulder_05.blp",
    "Interface\\Icons\\INV_Misc_Cape_02.blp",
    "Interface\\Icons\\INV_Chest_Chain.blp",
    "Interface\\Icons\\INV_Bracer_02.blp",
    "Interface\\Icons\\INV_Gauntlets_04.blp",
    "Interface\\Icons\\INV_Belt_03.blp",
    "Interface\\Icons\\INV_Pants_02.blp",
    "Interface\\Icons\\INV_Boots_01.blp",
    "Interface\\Icons\\INV_Jewelry_Ring_04.blp",
    "Interface\\Icons\\INV_Misc_Orb_01.blp",
    "Interface\\Icons\\INV_Shield_06.blp",
    "Interface\\Icons\\INV_Weapon_Bow_05.blp",
    // The Heroes tab as the client's character frame (issue #26): the paper doll's empty-slot
    // pictures (the client shows the chest one for the back too), the bank's empty slot, and an item
    // button's hover and picked highlights.
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Head.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Neck.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Shoulder.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Chest.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Wrists.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Hands.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Waist.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Legs.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Feet.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Finger.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Trinket.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-MainHand.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-SecondaryHand.blp",
    "Interface\\PaperDoll\\UI-PaperDoll-Slot-Ranged.blp",
    "Interface\\Buttons\\UI-EmptySlot-Disabled.blp",
    "Interface\\Buttons\\ButtonHilight-Square.blp",
    "Interface\\Buttons\\CheckButtonHilight.blp",
    // The bank as one solid frame (issue #27 D4 (a)): one socket of the 4x4 bag's grid, cut as a
    // tile so the bank's cells join into one frame. Of the 1.12.1 candidates, `UI-Bag-1x4` to
    // `-5x4` share the socket and the 4x4 has the most whole rows; `UI-BankFrame`'s sockets are
    // flat black with no art to tile, and `UI-BackpackBackground` has none.
    "Interface\\ContainerFrame\\UI-Bag-4x4.blp",
    // The Native HUD's unit frames (issue #36): the party and target frames, the elite border, the
    // name band, the casting bar's border and spark, and the debuff frame (`ui/skin.rs`'s `Part`).
    "Interface\\TargetingFrame\\UI-PartyFrame.blp",
    "Interface\\TargetingFrame\\UI-TargetingFrame.blp",
    "Interface\\TargetingFrame\\UI-TargetingFrame-Elite.blp",
    "Interface\\TargetingFrame\\UI-TargetingFrame-LevelBackground.blp",
    "Interface\\CastingBar\\UI-CastingBar-Border.blp",
    "Interface\\CastingBar\\UI-CastingBar-Spark.blp",
    "Interface\\Buttons\\UI-Debuff-Overlays.blp",
    // The Native run panel as the client's chat frame (issue #37): its ground and its tabs.
    "Interface\\ChatFrame\\ChatFrameBackground.blp",
    "Interface\\ChatFrame\\ChatFrameTab.blp",
    // The Native loot pop-up as the client's group loot frame (issue #37): the item slot, the name
    // plate, the bind-on-pickup dragon and corner (the gold border and fill are above).
    "Interface\\Buttons\\UI-EmptySlot.blp",
    "Interface\\MerchantFrame\\UI-Merchant-LabelSlots.blp",
    "Interface\\DialogFrame\\UI-DialogBox-Gold-Dragon.blp",
    "Interface\\DialogFrame\\UI-DialogBox-Gold-Corner.blp",
    // The other screens' pieces in Native (issue #37 I37.5): a text field's border, a panel's close
    // button, the hub's level badge ring.
    "Interface\\Common\\Common-Input-Border.blp",
    "Interface\\Buttons\\UI-Panel-MinimizeButton-Up.blp",
    "Interface\\Buttons\\UI-Panel-MinimizeButton-Down.blp",
    "Interface\\Buttons\\UI-Panel-MinimizeButton-Highlight.blp",
    "Interface\\Minimap\\MiniMap-TrackingBorder.blp",
    // An enemy frame's portrait by creature kind (issue #36 D2, `hud::native::kind_portrait`), all
    // eleven, though some are on the list from content too.
    "Interface\\Icons\\Ability_Tracking.blp",
    "Interface\\Icons\\Spell_Holy_PrayerOfHealing.blp",
    "Interface\\Icons\\Spell_Shadow_DarkSummoning.blp",
    "Interface\\Icons\\Spell_Shadow_SummonFelHunter.blp",
    "Interface\\Icons\\Spell_Nature_Polymorph.blp",
    "Interface\\Icons\\INV_Gizmo_02.blp",
    "Interface\\Icons\\INV_Misc_QuestionMark.blp",
    "Interface\\Icons\\Spell_Frost_SummonWaterElemental.blp",
    "Interface\\Icons\\Ability_Racial_Avatar.blp",
    "Interface\\Icons\\INV_Misc_Head_Dragon_01.blp",
    "Interface\\Icons\\Spell_Nature_StoneSkinTotem.blp",
];

/// `CreatureDisplayInfoExtra`'s worn columns that stand models (`benilla-units` `gear.rs`).
const COLUMN_HELM: usize = 0;
const COLUMN_SHOULDER: usize = 1;

/// Where a list's names come from, for the report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Family {
    Startup,
    Interior,
    Creature,
    Character,
    Item,
    Spell,
    Interface,
}

impl Family {
    pub const ALL: [Family; 7] = [
        Family::Startup,
        Family::Interior,
        Family::Creature,
        Family::Character,
        Family::Item,
        Family::Spell,
        Family::Interface,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Family::Startup => "startup",
            Family::Interior => "interiors",
            Family::Creature => "creatures",
            Family::Character => "characters",
            Family::Item => "items",
            Family::Spell => "spell visuals",
            Family::Interface => "interface",
        }
    }
}

/// What content says the game can show.
#[derive(Debug, Default)]
pub struct Wanted {
    /// Each dungeon's map and main WMO.
    pub interiors: BTreeSet<(u32, String)>,
    /// Each dungeon's Guild Hall view: its map, its building, and the ADT tile `[x, y]` under its
    /// camera (issue #21 round 2).
    pub views: BTreeSet<(u32, String, [u32; 2])>,
    pub creature_displays: BTreeSet<u32>,
    /// Item displays creatures hold.
    pub held: BTreeSet<u32>,
    /// Each wearable item's display with where it goes.
    pub items: BTreeMap<u32, BTreeSet<Worn>>,
    /// `ChrRaces` id with its dial ranges.
    pub races: BTreeMap<u8, AppearanceRanges>,
    pub visuals: BTreeSet<u32>,
    pub icons: BTreeSet<String>,
    /// Content's display art: client texture paths under an `art` key or in a `portraits` array.
    pub art: BTreeSet<String>,
}

/// Where an item stands on a body, which picks its models' folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Worn {
    Helm,
    Shoulder,
    Weapon,
    Shield,
    Cape,
    /// Only region textures on the body.
    Body,
}

impl Worn {
    fn of(slot: SlotKind, armor: ArmorType) -> Option<Worn> {
        Some(match slot {
            SlotKind::Head => Worn::Helm,
            SlotKind::Shoulder => Worn::Shoulder,
            SlotKind::Back => Worn::Cape,
            SlotKind::OneHand | SlotKind::MainHandOnly | SlotKind::TwoHand | SlotKind::Ranged => {
                Worn::Weapon
            }
            SlotKind::OffHand if armor == ArmorType::Shield => Worn::Shield,
            SlotKind::OffHand => Worn::Weapon,
            SlotKind::Chest
            | SlotKind::Wrist
            | SlotKind::Hands
            | SlotKind::Waist
            | SlotKind::Legs
            | SlotKind::Feet => Worn::Body,
            SlotKind::Neck | SlotKind::Finger | SlotKind::Trinket => return None,
        })
    }
}

impl Wanted {
    /// Read from a loaded pack, plus every `icon` in its files, whatever kind holds it.
    pub fn from_content(db: &ContentDb, pack: &Path) -> Result<Self> {
        let mut wanted = Wanted::default();
        for (_, dungeon) in db.table::<kind::Dungeon>().iter() {
            wanted
                .interiors
                .insert((dungeon.interior.map_id, dungeon.interior.wmo.clone()));
            if let Some(view) = &dungeon.hall_view {
                wanted.views.insert((
                    view.map_id,
                    view.wmo.clone(),
                    view_tile(view.camera.pos_milli),
                ));
            }
        }
        for (_, creature) in db.table::<kind::Creature>().iter() {
            let display = &creature.display;
            wanted.creature_displays.insert(display.display_id);
            let held = &display.held;
            wanted.held.extend(
                [held.main_hand, held.off_hand, held.ranged]
                    .into_iter()
                    .flatten(),
            );
        }
        for (_, item) in db.table::<kind::Item>().iter() {
            if item.display_id == 0 {
                continue;
            }
            if let Some(worn) = Worn::of(item.slot_kind, item.armor_type) {
                wanted
                    .items
                    .entry(item.display_id)
                    .or_default()
                    .insert(worn);
            }
        }
        for (_, race) in db.table::<kind::Race>().iter() {
            let id = u8::try_from(race.display.race_id).context("a race id past a byte")?;
            wanted.races.insert(id, race.appearance_ranges.clone());
        }
        for (_, ability) in db.table::<kind::Ability>().iter() {
            if ability.visual.spell_visual != 0 {
                wanted.visuals.insert(ability.visual.spell_visual);
            }
        }
        collect_icons(pack, &mut wanted.icons, &mut wanted.art)?;
        Ok(wanted)
    }
}

/// How many tiles around a hall view's camera the list takes on each axis: the engine's stream
/// window is about 1.5 tiles at the default far clip (`benilla-world` `terrain_stream/window.rs`).
pub const VIEW_TILES: u32 = 2;

/// The ADT tile `[x, y]` (the file name's order) under a camera at `pos_milli`, WoW world
/// coordinates in milli-yards, by the fork's own `world_to_tile`.
pub fn view_tile(pos_milli: [i32; 3]) -> [u32; 2] {
    let yards = |c: i32| c as f32 / 1000.0;
    let (x, y) = world_to_tile(yards(pos_milli[0]), yards(pos_milli[1]));
    [x, y]
}

/// Every string under an `icon` key in the pack's JSON, recursively, and the display art
/// ([`art_in`]).
fn collect_icons(
    dir: &Path,
    into: &mut BTreeSet<String>,
    art: &mut BTreeSet<String>,
) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .collect::<std::io::Result<_>>()?;
    entries.sort_by_key(std::fs::DirEntry::path);
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            collect_icons(&path, into, art)?;
        } else if path.extension().is_some_and(|e| e == "json") {
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("reading {}", path.display()))?;
            let value: serde_json::Value = serde_json::from_str(&text)
                .with_context(|| format!("parsing {}", path.display()))?;
            icons_in(&value, into);
            art_in(&value, art);
        }
    }
    Ok(())
}

/// Every client texture path under an `art` key, or in a `portraits` array (issue #19: a
/// dungeon's picture, a race's portraits).
fn art_in(value: &serde_json::Value, into: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, inner) in map {
                match (key.as_str(), inner) {
                    ("art", serde_json::Value::String(path)) if !path.is_empty() => {
                        into.insert(path.clone());
                    }
                    ("portraits", serde_json::Value::Array(paths)) => {
                        for path in paths.iter().filter_map(serde_json::Value::as_str) {
                            if !path.is_empty() {
                                into.insert(path.to_owned());
                            }
                        }
                    }
                    _ => art_in(inner, into),
                }
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|v| art_in(v, into)),
        _ => {}
    }
}

fn icons_in(value: &serde_json::Value, into: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, inner) in map {
                match (key.as_str(), inner) {
                    ("icon", serde_json::Value::String(icon)) if !icon.is_empty() => {
                        into.insert(icon.clone());
                    }
                    _ => icons_in(inner, into),
                }
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|v| icons_in(v, into)),
        _ => {}
    }
}

/// The two files a texture reference may live in, as `benilla-assets`' `sprite_candidates` orders
/// them: any three-character extension stripped, then `.tga` first for a `.tga` name and `.blp` first
/// otherwise. The first the client has is the one read.
pub fn texture_candidates(name: &str) -> [String; 2] {
    let normalized = name.replace('/', "\\").to_ascii_lowercase();
    let stem = match normalized.len().checked_sub(4) {
        Some(dot) if normalized.as_bytes()[dot] == b'.' => &normalized[..dot],
        _ => normalized.as_str(),
    };
    if normalized.ends_with(".tga") {
        [format!("{stem}.tga"), format!("{stem}.blp")]
    } else {
        [format!("{stem}.blp"), format!("{stem}.tga")]
    }
}

/// A helm's model for one race and sex, `<stem>_<prefix><M|F>.m2` (`benilla-units` `gear.rs`).
pub fn helm_file(model: &str, prefix: &str, sex: u8) -> String {
    let letter = if sex == 1 { 'F' } else { 'M' };
    let stem = model
        .strip_suffix(".m2")
        .or_else(|| model.strip_suffix(".mdx"))
        .unwrap_or(model);
    format!("{stem}_{prefix}{letter}.m2")
}

/// The derived lists and what the client lacks.
#[derive(Debug, Default)]
pub struct Derived {
    /// Every name, in its one spelling, with the first family that asked for it.
    pub names: BTreeMap<String, Family>,
    /// What the game reads before a scene, for the loader's first-run bar.
    pub preload: BTreeSet<String>,
    /// A reference no candidate of which the client has, with who made it.
    pub absent: BTreeMap<String, String>,
}

impl Derived {
    pub fn count(&self, family: Family) -> usize {
        self.names.values().filter(|f| **f == family).count()
    }
}

/// The client's tables, loaded once.
struct Tables {
    creatures: CreatureCatalog,
    sections: CharSections,
    items: ItemDisplayCatalog,
    create: CharCreateCatalog,
    races: ChrRaces,
    visuals: SpellVisualCatalog,
    ground: GroundEffectCatalog,
}

struct Walk<'a> {
    chain: &'a mut Chain,
    out: Derived,
    family: Family,
    models_seen: BTreeSet<String>,
    /// Decoded textures the composite plans read, by name.
    decoded: HashMap<String, Option<BlpMipChain>>,
}

impl Walk<'_> {
    /// `name` if the client has it, in the export's spelling.
    fn add(&mut self, name: &str) -> bool {
        let Ok(spelled) = checked_name(name) else {
            return false;
        };
        if !self.chain.contains(&spelled) {
            return false;
        }
        self.out.names.entry(spelled).or_insert(self.family);
        true
    }

    /// Like [`Self::add`], noting a miss.
    fn require(&mut self, name: &str, by: &str) -> bool {
        let found = self.add(name);
        if !found {
            self.note_absent(name, by);
        }
        found
    }

    fn note_absent(&mut self, name: &str, by: &str) {
        let spelled = checked_name(name).unwrap_or_else(|_| name.to_owned());
        self.out
            .absent
            .entry(spelled)
            .or_insert_with(|| by.to_owned());
    }

    /// A texture by the engine's candidates; a `.tga` brings its stored mips, `_mip1.tga` on.
    fn texture(&mut self, name: &str, by: &str) {
        let candidates = texture_candidates(name);
        for candidate in &candidates {
            if self.add(candidate) {
                if let Some(stem) = candidate.strip_suffix(".tga") {
                    for level in 1.. {
                        if !self.add(&format!("{stem}_mip{level}.tga")) {
                            break;
                        }
                    }
                }
                return;
            }
        }
        self.note_absent(&candidates[0], by);
    }

    /// A model and everything its load asks for: batch textures, stage-1 textures, particle and
    /// ribbon textures, and each emitter's child models (`benilla-assets` `m2.rs`).
    fn model(&mut self, raw: &str, by: &str) {
        let Some(name) = m2_file_name(raw) else {
            self.note_absent(raw, by);
            return;
        };
        if !self.models_seen.insert(name.clone()) {
            return;
        }
        if !self.require(&name, by) {
            return;
        }
        let Ok(bytes) = self.chain.read(&name) else {
            return;
        };
        let mut textures = Vec::new();
        let mut children = Vec::new();
        if let Ok(subs) = parse_m2_render_submeshes(&bytes, "", &[]) {
            for sub in subs {
                textures.extend(sub.texture);
                textures.extend(sub.stage1.and_then(|s| s.texture));
            }
        }
        if let Ok(emitters) = parse_m2_particle_emitters(&bytes) {
            for emitter in emitters {
                textures.extend(emitter.texture);
                children.extend(emitter.recursion_model);
                children.extend(emitter.geometry_model);
            }
        }
        if let Ok(ribbons) = parse_m2_ribbon_emitters(&bytes) {
            textures.extend(ribbons.into_iter().filter_map(|r| r.texture));
        }
        for texture in textures {
            self.texture(&texture, &name);
        }
        for child in children {
            self.model(&child, &name);
        }
    }

    /// A WMO at a placement: root, every group the client has, the textures the groups' batches use,
    /// doodad set 0 and `set`, and the skybox (`benilla-assets` `wmo.rs`, `terrain_stream/spawn`).
    fn wmo(&mut self, raw: &str, set: u16, by: &str) -> Result<()> {
        let name = raw.replace('/', "\\").to_ascii_lowercase();
        if !self.require(&name, by) {
            return Ok(());
        }
        let bytes = self.chain.read(&name)?;
        let root = parse_wmo_root(&bytes).with_context(|| format!("parsing {name}"))?;
        let stem = name.strip_suffix(".wmo").unwrap_or(&name).to_owned();
        for group in 0..root.group_count() {
            let group_name = format!("{stem}_{group:03}.wmo");
            if !self.add(&group_name) {
                continue;
            }
            let group_bytes = self.chain.read(&group_name)?;
            let subs = wmo_group_submeshes(&group_bytes, &root)
                .with_context(|| format!("parsing {group_name}"))?;
            for texture in subs.into_iter().filter_map(|s| s.texture) {
                self.texture(&texture, &group_name);
            }
        }
        let mut sets = BTreeSet::from([0usize]);
        sets.insert(usize::from(set));
        let doodads = root.doodads();
        for s in sets {
            let Some(range) = root.doodad_sets().get(s) else {
                continue;
            };
            let (start, count) = (range.start as usize, range.count as usize);
            let models: Vec<String> = doodads
                .iter()
                .skip(start)
                .take(count)
                .map(|d| d.model.clone())
                .collect();
            for model in models {
                self.model(&model, &name);
            }
        }
        if let Some(skybox) = root.skybox().map(str::to_owned) {
            self.model(&skybox, &name);
        }
        Ok(())
    }

    /// A map's WDT and WDL, the WDT parsed; an error when the client has no WDT (noted against `by`).
    fn map(&mut self, dir: &str, by: &str) -> Result<(String, WdtFile)> {
        let wdt_name = format!("World\\Maps\\{dir}\\{dir}.wdt");
        if !self.require(&wdt_name, by) {
            bail!("{wdt_name}: not in the client");
        }
        self.add(&format!("World\\Maps\\{dir}\\{dir}.wdl"));
        let wdt = WdtReader::new(
            Cursor::new(self.chain.read(&wdt_name)?),
            WowVersion::Classic,
        )
        .read()
        .map_err(|e| anyhow::anyhow!("parsing {wdt_name}: {e}"))?;
        Ok((wdt_name, wdt))
    }

    /// A dungeon's map: its WDT and WDL, then its one WMO, or on a tiled map every tile with an ADT.
    fn interior(&mut self, tables: &Tables, dir: &str, wmo: &str) -> Result<()> {
        let (wdt_name, wdt) = self.map(dir, wmo)?;
        if let Some(global) = wdt.global_wmo() {
            return self.wmo(&global.model, global.doodad_set, &wdt_name);
        }
        let mut wmos_seen = BTreeSet::new();
        for ty in 0..64 {
            for tx in 0..64 {
                if wdt.get_tile(tx, ty).is_some_and(|t| t.has_adt) {
                    self.tile(tables, dir, &wdt_name, [tx, ty], &mut wmos_seen)?;
                }
            }
        }
        Ok(())
    }

    /// A hall view's map: its WDT and WDL, then every tile with an ADT within [`VIEW_TILES`] of
    /// the camera's `tile`, or a WMO-only map's one WMO (issue #21 round 2, `[PRES-091]`).
    fn view(&mut self, tables: &Tables, dir: &str, wmo: &str, tile: [u32; 2]) -> Result<()> {
        let (wdt_name, wdt) = self.map(dir, wmo)?;
        if let Some(global) = wdt.global_wmo() {
            return self.wmo(&global.model, global.doodad_set, &wdt_name);
        }
        let near = |c: u32| c.saturating_sub(VIEW_TILES)..=(c + VIEW_TILES).min(63);
        let mut wmos_seen = BTreeSet::new();
        for ty in near(tile[1]) {
            for tx in near(tile[0]) {
                let (tx, ty) = (tx as usize, ty as usize);
                if wdt.get_tile(tx, ty).is_some_and(|t| t.has_adt) {
                    self.tile(tables, dir, &wdt_name, [tx, ty], &mut wmos_seen)?;
                }
            }
        }
        Ok(())
    }

    /// One ADT tile of a tiled map and what it needs: its terrain textures, ground clutter, WMOs
    /// (each placement once, by `unique_id` in `wmos_seen`) and doodads.
    fn tile(
        &mut self,
        tables: &Tables,
        dir: &str,
        wdt_name: &str,
        [tx, ty]: [usize; 2],
        wmos_seen: &mut BTreeSet<u32>,
    ) -> Result<()> {
        let adt = format!("World\\Maps\\{dir}\\{dir}_{tx}_{ty}.adt");
        if !self.require(&adt, wdt_name) {
            return Ok(());
        }
        let tile = adt_to_tile_mesh(&self.chain.read(&adt)?).with_context(|| adt.clone())?;
        let mut effects = BTreeSet::new();
        for chunk in &tile.chunks {
            for texture in &chunk.layer_textures {
                self.terrain_texture(texture, &adt);
            }
            effects.extend(chunk.layer_effect_ids.iter().copied().filter(|e| *e != 0));
        }
        for effect in effects {
            let models: Vec<String> = tables
                .ground
                .effect(effect)
                .map(|e| e.models().into_iter().map(str::to_owned).collect())
                .unwrap_or_default();
            for model in models {
                self.model(&model, &adt);
            }
        }
        for w in &tile.wmos {
            if wmos_seen.insert(w.unique_id) {
                self.wmo(&w.model, w.doodad_set, &adt)?;
            }
        }
        for d in &tile.doodads {
            self.model(&d.model, &adt);
        }
        Ok(())
    }

    /// A terrain layer: `<stem>_s` first, then the name itself, each by the texture candidates
    /// (`benilla-assets` `adt.rs`). 1.12 ships no `_s`, so the plain name is the one read.
    fn terrain_texture(&mut self, name: &str, by: &str) {
        let [blp, _] = texture_candidates(name);
        let stem = blp.strip_suffix(".blp").unwrap_or(&blp);
        let specular = format!("{stem}_s.blp");
        for candidate in texture_candidates(&specular)
            .into_iter()
            .chain(texture_candidates(name))
        {
            if self.add(&candidate) {
                return;
            }
        }
        self.note_absent(&blp, by);
    }

    /// One composite plan's reads, as `benilla-units` runs it: the first candidate of each layer that
    /// decodes. Each read is the engine's own decode, cached by name.
    fn composite(&mut self, tables: &Tables, npc: &NpcAppearance, by: &str) -> Result<()> {
        let mut worn: [Option<&ItemDisplay>; 8] = [None; 8];
        for (slot, id) in npc.equipment[2..].iter().enumerate() {
            if *id != 0 {
                worn[slot] = tables.items.get(*id);
            }
        }
        let Some(plan) = tables.sections.composite_plan(
            npc.race,
            npc.sex,
            npc.skin,
            npc.face,
            npc.facial_hair,
            npc.hair_style,
            npc.hair_color,
            worn,
            None,
            false,
        ) else {
            self.note_absent(
                &format!("CharSections skin {}/{}/{}", npc.race, npc.sex, npc.skin),
                by,
            );
            return Ok(());
        };
        let mut read = Vec::new();
        let chain = &mut *self.chain;
        let decoded = &mut self.decoded;
        let result = plan.run(|path| {
            let key = path.replace('/', "\\").to_ascii_lowercase();
            let entry = decoded.entry(key.clone()).or_insert_with(|| {
                chain
                    .read(&key)
                    .ok()
                    .and_then(|bytes| blp_bytes_to_mip_chain(&bytes).ok())
            });
            match entry {
                Some(texture) => {
                    read.push(key);
                    Ok(texture.clone())
                }
                None => bail!("{key}: not in the client"),
            }
        });
        if let Err(error) = result {
            self.note_absent(&format!("{error:#}"), by);
        }
        for name in read {
            self.add(&name);
        }
        Ok(())
    }

    /// A humanoid's hair and fur sheets, which the model's own batches wear (`benilla-units`
    /// `body.rs`).
    fn hair_and_fur(&mut self, tables: &Tables, npc: &NpcAppearance, by: &str) {
        let hair = tables
            .sections
            .hair_mesh_texture(npc.race, npc.sex, npc.hair_style, npc.hair_color)
            .map(str::to_owned);
        let fur = tables
            .sections
            .skin_extra_texture(npc.race, npc.sex, npc.skin)
            .map(str::to_owned);
        for name in [hair, fur].into_iter().flatten() {
            self.texture(&name, by);
        }
    }

    /// An item model standing in `folder`, with the display's texture beside it.
    fn rider(&mut self, folder: &str, model: &str, texture: Option<&str>, by: &str) {
        let path = format!("Item\\ObjectComponents\\{folder}\\{model}");
        self.model(&path, by);
        if let Some(texture) = texture.filter(|t| !t.is_empty()) {
            self.texture(
                &format!("Item\\ObjectComponents\\{folder}\\{texture}"),
                &path,
            );
        }
    }

    /// A worn helm on one race and sex.
    fn helm(&mut self, tables: &Tables, row: &ItemDisplay, race: u8, sex: u8, by: &str) {
        let (Some(model), Some(prefix)) = (
            row.model[0].as_deref(),
            tables.races.client_prefix(u32::from(race)),
        ) else {
            return;
        };
        let file = helm_file(model, prefix, sex);
        self.rider("Head", &file, row.model_texture[0].as_deref(), by);
    }

    /// Both shoulders: the display's first column is the left.
    fn shoulders(&mut self, row: &ItemDisplay, by: &str) {
        for column in 0..2 {
            if let Some(model) = row.model[column].as_deref() {
                self.rider("Shoulder", model, row.model_texture[column].as_deref(), by);
            }
        }
    }

    /// An item's region textures on a body: for each sex, the first of `_U` and the sex's letter the
    /// client has (`equip_region_candidates`). Composite reads go by the index, so this costs no
    /// request for a candidate the export lacks.
    fn regions(&mut self, row: &ItemDisplay, by: &str) {
        for (layer, name) in row.region_textures.iter().enumerate() {
            let Some(name) = name.as_deref().filter(|n| !n.is_empty()) else {
                continue;
            };
            for sex in 0..2 {
                let candidates = equip_region_candidates(layer, name, sex);
                if !candidates.iter().any(|c| self.add(c)) {
                    self.note_absent(&candidates[0], by);
                }
            }
        }
    }

    /// A creature display: its model, `Monster` skins beside it, and a humanoid's body, hair, fur,
    /// helm and shoulders (`benilla-units` `body.rs`, `gear.rs`).
    fn creature(&mut self, tables: &Tables, display: u32) -> Result<()> {
        let by = format!("creature display {display}");
        let Some(model) = tables.creatures.model(display) else {
            self.note_absent(&by, "content");
            return Ok(());
        };
        self.model(&model.model_path, &by);
        let dir = model
            .model_path
            .rsplit_once(['\\', '/'])
            .map_or("", |(dir, _)| dir)
            .to_owned();
        for skin in model.textures.iter().flatten() {
            if !skin.is_empty() {
                self.texture(&format!("{dir}\\{skin}"), &by);
            }
        }
        let Some(npc) = model.npc_appearance else {
            return Ok(());
        };
        let character = model
            .model_path
            .get(..10)
            .is_some_and(|p| p.eq_ignore_ascii_case("character\\"));
        if character {
            match npc.bake_name.as_deref() {
                Some(bake) => self.texture(&format!("Textures\\BakedNpcTextures\\{bake}"), &by),
                None => self.composite(tables, &npc, &by)?,
            }
            self.hair_and_fur(tables, &npc, &by);
        }
        if let Some(row) = tables.items.get(npc.equipment[COLUMN_HELM]) {
            self.helm(tables, row, npc.race, npc.sex, &by);
        }
        if let Some(row) = tables.items.get(npc.equipment[COLUMN_SHOULDER]) {
            self.shoulders(row, &by);
        }
        Ok(())
    }

    /// One race and sex across content's dial ranges. The composite's layers depend on the dials in
    /// three independent pairs (skin and face; facial hair and hair colour; hair style and colour),
    /// so each pair is walked with the others at 0.
    fn character(
        &mut self,
        tables: &Tables,
        race: u8,
        sex: u8,
        ranges: &AppearanceRanges,
    ) -> Result<()> {
        // The sex's own counts (`[GUILD-032]`).
        let ranges = ranges.for_gender(sex);
        let by = format!("race {race} sex {sex}");
        let Some(display) = tables.create.body_display(race, sex) else {
            self.note_absent(&by, "ChrRaces");
            return Ok(());
        };
        let Some(model) = tables.creatures.model(display) else {
            self.note_absent(&format!("creature display {display}"), &by);
            return Ok(());
        };
        self.model(&model.model_path, &by);
        let bare = NpcAppearance {
            race,
            sex,
            skin: 0,
            face: 0,
            hair_style: 0,
            hair_color: 0,
            facial_hair: 0,
            equipment: [0; 10],
            bake_name: None,
        };
        let mut looks = Vec::new();
        for skin in 0..ranges.skin {
            for face in 0..ranges.face {
                looks.push(NpcAppearance {
                    skin,
                    face,
                    ..bare.clone()
                });
            }
        }
        for hair_color in 0..ranges.hair_color {
            for facial_hair in 0..ranges.facial_feature {
                looks.push(NpcAppearance {
                    hair_color,
                    facial_hair,
                    ..bare.clone()
                });
            }
            for hair_style in 0..ranges.hair_style {
                looks.push(NpcAppearance {
                    hair_color,
                    hair_style,
                    ..bare.clone()
                });
            }
        }
        for look in looks {
            self.composite(tables, &look, &by)?;
            self.hair_and_fur(tables, &look, &by);
        }
        Ok(())
    }

    /// A spell visual: each kit's effect models and its beam's texture, the missile and the area
    /// effect (`benilla-units` `fx.rs`: `kit_effects`, `missile_effect`; `beam.rs`: `kit_beam`, whose
    /// rule is repeated here).
    fn visual(&mut self, tables: &Tables, id: u32) {
        let by = format!("spell visual {id}");
        let Some(stages) = tables.visuals.stages(id).copied() else {
            self.note_absent(&by, "content");
            return;
        };
        let mut models = Vec::new();
        for kit in [
            stages.precast,
            stages.cast,
            stages.impact,
            stages.state,
            stages.channel,
        ] {
            let beam = tables
                .visuals
                .kit(kit)
                .and_then(|kit| kit.chain_proc())
                .filter(|chain| chain.beams > 0)
                .and_then(|chain| tables.visuals.chain_effect(chain.effect_id));
            if let Some(beam) = beam {
                self.texture(&beam.texture.clone(), &by);
            }
            if let Some(kit) = tables.visuals.kit(kit) {
                models.extend(
                    kit.effects()
                        .filter_map(|(_, effect)| tables.visuals.effect_path(effect))
                        .map(str::to_owned),
                );
            }
        }
        for effect in [stages.missile_model, stages.area_effect] {
            models.extend(tables.visuals.effect_path(effect).map(str::to_owned));
        }
        for model in models {
            self.model(&model, &by);
        }
    }
}

/// Every file `wanted` can make the game ask for, from the client at `chain`.
pub fn derive(chain: &mut Chain, wanted: &Wanted) -> Result<Derived> {
    let maps = load_map_catalog(chain)?;
    let tables = Tables {
        creatures: load_creature_catalog(chain)?,
        sections: CharSections::load(chain)?,
        items: load_item_display_catalog(chain)?,
        create: CharCreateCatalog::load(chain)?,
        races: load_chr_races(chain)?,
        visuals: load_spell_visual_catalog(chain)?,
        ground: load_ground_effect_catalog(chain, true)?,
    };
    let mut walk = Walk {
        chain,
        out: Derived::default(),
        family: Family::Startup,
        models_seen: BTreeSet::new(),
        decoded: HashMap::new(),
    };

    for name in STARTUP_TABLES {
        walk.require(name, "startup");
    }
    for name in STARTUP_TEXTURES {
        walk.texture(name, "startup");
    }
    for (dir, stem) in LIQUIDS {
        for frame in 1.. {
            if !walk.add(&format!("XTextures\\{dir}\\{stem}.{frame}.blp")) {
                if frame == 1 {
                    walk.note_absent(&format!("XTextures\\{dir}\\{stem}.1.blp"), "startup");
                }
                break;
            }
        }
    }
    for model in STARTUP_MODELS {
        walk.model(model, "startup");
    }
    walk.out.preload = walk.out.names.keys().cloned().collect();

    walk.family = Family::Interior;
    for (map_id, wmo) in &wanted.interiors {
        let dir = maps
            .directory(*map_id)
            .with_context(|| format!("map {map_id}: not in Map.dbc"))?
            .to_owned();
        walk.interior(&tables, &dir, wmo)?;
    }
    for (map_id, wmo, tile) in &wanted.views {
        let dir = maps
            .directory(*map_id)
            .with_context(|| format!("map {map_id}: not in Map.dbc"))?
            .to_owned();
        walk.view(&tables, &dir, wmo, *tile)?;
    }

    walk.family = Family::Creature;
    for display in &wanted.creature_displays {
        walk.creature(&tables, *display)?;
    }
    for display in &wanted.held {
        let by = format!("held item display {display}");
        let Some(row) = tables.items.get(*display) else {
            walk.note_absent(&by, "content");
            continue;
        };
        // A held display can be a weapon, a torch or a shield; its folder is whichever has it.
        if let Some(model) = row.model[0].as_deref() {
            let folder = ["Weapon", "Shield"]
                .into_iter()
                .find(|f| {
                    m2_file_name(&format!("Item\\ObjectComponents\\{f}\\{model}"))
                        .is_some_and(|n| walk.chain.contains(&n))
                })
                .unwrap_or("Weapon");
            walk.rider(folder, model, row.model_texture[0].as_deref(), &by);
        }
    }

    walk.family = Family::Character;
    for (race, ranges) in &wanted.races {
        for sex in 0..ranges.gender().min(2) {
            walk.character(&tables, *race, sex, ranges)?;
        }
    }

    walk.family = Family::Item;
    for (display, places) in &wanted.items {
        let by = format!("item display {display}");
        let Some(row) = tables.items.get(*display) else {
            walk.note_absent(&by, "content");
            continue;
        };
        walk.regions(row, &by);
        for place in places {
            match place {
                Worn::Helm => {
                    for (race, ranges) in &wanted.races {
                        for sex in 0..ranges.gender().min(2) {
                            walk.helm(&tables, row, *race, sex, &by);
                        }
                    }
                }
                Worn::Shoulder => walk.shoulders(row, &by),
                Worn::Weapon | Worn::Shield => {
                    let folder = if *place == Worn::Shield {
                        "Shield"
                    } else {
                        "Weapon"
                    };
                    if let Some(model) = row.model[0].as_deref() {
                        walk.rider(folder, model, row.model_texture[0].as_deref(), &by);
                    }
                }
                Worn::Cape => {
                    if let Some(texture) = row.model_texture[0].as_deref() {
                        walk.texture(&format!("Item\\ObjectComponents\\Cape\\{texture}"), &by);
                    }
                }
                Worn::Body => {}
            }
        }
    }

    walk.family = Family::Spell;
    for visual in &wanted.visuals {
        walk.visual(&tables, *visual);
    }

    walk.family = Family::Interface;
    for icon in &wanted.icons {
        walk.texture(&format!("Interface\\Icons\\{icon}"), "content icon");
    }
    for path in &wanted.art {
        walk.require(&path.replace('/', "\\"), "content art");
    }
    for name in INTERFACE_FILES {
        walk.require(name, "idle-render-wenilla");
    }
    for name in FRAME_FILES {
        walk.require(name, "idle-app frame textures");
    }

    Ok(walk.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // [ARCH-070] A texture is read by the engine's candidates, so the derived name is the one fetched.
    #[test]
    fn a_texture_tries_blp_then_tga_and_a_tga_name_the_other_way() {
        assert_eq!(
            texture_candidates(r"Creature\Kobold\KoboldSkin.BLP"),
            [
                r"creature\kobold\koboldskin.blp",
                r"creature\kobold\koboldskin.tga"
            ]
        );
        assert_eq!(
            texture_candidates("Textures/BakedNpcTextures/Abc"),
            [
                r"textures\bakednpctextures\abc.blp",
                r"textures\bakednpctextures\abc.tga"
            ]
        );
        assert_eq!(
            texture_candidates("Spells/Glow.tga"),
            [r"spells\glow.tga", r"spells\glow.blp"]
        );
    }

    // [ARCH-070] A helm has a model per race and sex.
    #[test]
    fn a_helm_names_its_race_and_sex() {
        assert_eq!(
            helm_file("Helm_Plate_A_01.mdx", "Hu", 0),
            "Helm_Plate_A_01_HuM.m2"
        );
        assert_eq!(
            helm_file("Helm_Cloth_B_02.m2", "Or", 1),
            "Helm_Cloth_B_02_OrF.m2"
        );
    }

    #[test]
    fn worn_items_go_to_their_folders() {
        assert_eq!(Worn::of(SlotKind::Head, ArmorType::Plate), Some(Worn::Helm));
        assert_eq!(
            Worn::of(SlotKind::OffHand, ArmorType::Shield),
            Some(Worn::Shield)
        );
        assert_eq!(
            Worn::of(SlotKind::OffHand, ArmorType::None),
            Some(Worn::Weapon)
        );
        assert_eq!(
            Worn::of(SlotKind::Ranged, ArmorType::None),
            Some(Worn::Weapon)
        );
        assert_eq!(
            Worn::of(SlotKind::Chest, ArmorType::Cloth),
            Some(Worn::Body)
        );
        assert_eq!(Worn::of(SlotKind::Finger, ArmorType::None), None);
    }

    // [ARCH-070] Icons come from every kind of content that has one, found by key.
    #[test]
    fn every_icon_key_is_found_wherever_it_sits() {
        let value = serde_json::json!({
            "kind": "boon",
            "items": [{ "icon": "Spell_Holy_Renew", "nested": { "icon": "INV_Axe_09" } }, { "icon": "" }]
        });
        let mut icons = BTreeSet::new();
        icons_in(&value, &mut icons);
        assert_eq!(
            icons.into_iter().collect::<Vec<_>>(),
            ["INV_Axe_09", "Spell_Holy_Renew"]
        );
    }

    // [PRES-091] A hall view's tile (issue #21 round 2) is the fork's `world_to_tile`: tile 32 at
    // the map's centre, lower toward positive world coordinates, higher toward negative, and the
    // file name's x comes from world y.
    #[test]
    fn a_view_tile_follows_the_forks_tile_maths() {
        assert_eq!(view_tile([0, 0, 0]), [32, 32]);
        // 1000 yards north (world +x) is tile y 30; 1000 yards west (world +y) is tile x 30.
        assert_eq!(view_tile([1_000_000, 0, 0]), [32, 30]);
        assert_eq!(view_tile([0, 1_000_000, 5_000]), [30, 32]);
        assert_eq!(view_tile([-1_000_000, -1_000_000, 0]), [33, 33]);
    }

    // [PRES-091] A dungeon's `hall_view` reaches `Wanted.views` with its map, building and the
    // tile under its camera; a dungeon with none adds nothing.
    #[test]
    fn a_hall_view_reaches_the_wanted_views() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/idle-content/tests/packs/valid");
        let mut files = BTreeMap::new();
        read_tree(&root, &root, &mut files);
        let db = idle_content::load_bytes(&listed(&files)).expect("the valid pack loads");
        let wanted = Wanted::from_content(&db, &root.join("dungeons")).unwrap();
        assert!(wanted.views.is_empty(), "{:?}", wanted.views);

        let name = "dungeons/rfc/dungeon.json";
        let mut value: serde_json::Value = serde_json::from_slice(&files[name]).unwrap();
        value["items"][0]["hall_view"] = serde_json::json!({
            "map_id": 1,
            "wmo": "world/wmo/kalimdor/orgrimmar/orgrimmar.wmo",
            "camera": {
                "pos_milli": [-1_000_000, 1_000_000, 0],
                "look_at_milli": [-1_010_000, 1_000_000, 0],
                "fov_deg": 55
            }
        });
        files.insert(name.to_owned(), serde_json::to_vec(&value).unwrap());
        let db = idle_content::load_bytes(&listed(&files)).expect("the view is valid");
        let wanted = Wanted::from_content(&db, &root.join("dungeons")).unwrap();
        assert_eq!(
            wanted.views.into_iter().collect::<Vec<_>>(),
            [(
                1,
                "world/wmo/kalimdor/orgrimmar/orgrimmar.wmo".to_owned(),
                [30, 33]
            )]
        );
    }

    fn read_tree(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                read_tree(root, &path, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_string_lossy();
                out.insert(rel.replace('\\', "/"), std::fs::read(&path).unwrap());
            }
        }
    }

    fn listed(files: &BTreeMap<String, Vec<u8>>) -> Vec<(&str, &[u8])> {
        files
            .iter()
            .map(|(p, b)| (p.as_str(), b.as_slice()))
            .collect()
    }

    // [PRES-091] A spec's `art` (issue #21), inline in its class file's `specs` array, reaches the
    // list.
    #[test]
    fn spec_art_inside_a_class_file_is_found() {
        let value = serde_json::json!({
            "items": [{
                "id": "class:warrior",
                "specs": [
                    { "id": "spec:warrior.protection", "icon": "INV_Shield_06",
                      "art": "Interface/TalentFrame/WarriorProtection-TopLeft.blp" },
                    { "id": "spec:warrior.fury" }
                ]
            }]
        });
        let mut art = BTreeSet::new();
        art_in(&value, &mut art);
        assert_eq!(
            art.into_iter().collect::<Vec<_>>(),
            ["Interface/TalentFrame/WarriorProtection-TopLeft.blp"]
        );
    }

    // [PRES-091] Content's display art (a dungeon's `art`, a race's `portraits`) reaches the list.
    #[test]
    fn art_and_portraits_are_found_by_key() {
        let value = serde_json::json!({
            "items": [
                { "art": "Interface/Glues/LoadingScreens/LoadScreenDeadmines.blp", "icon": "X" },
                { "display": { "race_id": 2, "portraits": ["A.blp", "B.blp", ""] } },
                { "art": "" }
            ]
        });
        let mut art = BTreeSet::new();
        art_in(&value, &mut art);
        assert_eq!(
            art.into_iter().collect::<Vec<_>>(),
            [
                "A.blp",
                "B.blp",
                "Interface/Glues/LoadingScreens/LoadScreenDeadmines.blp"
            ]
        );
    }
}
