//! The Native theme's HUD pieces (issue #36, `[PRES-128]`): the client's unit frames, cast bar and
//! aura look. The frame builders come with tasks I36.4 and I36.5; this holds what they draw from.
//!
//! Tags: PRES-091, PRES-128.

use idle_content::run::CreatureKind;

/// An enemy frame's portrait (issue #36 D2 (a)): one stock client icon per creature kind, the icon
/// stem as `Interface/Icons/<stem>.blp` names it. Most are the hunter's Track spells' icons (Track
/// Beasts, Humanoids, Undead, Demons, Elementals, Giants, Dragonkin), whose pictures the client already
/// ties to a kind. It is a fixed display picture, like `SlotGroup::icon`, not tuning, so it is not
/// content. Each is on the asset list (`FRAME_FILES`).
pub fn kind_portrait(kind: CreatureKind) -> &'static str {
    match kind {
        CreatureKind::Beast => "Ability_Tracking",
        CreatureKind::Humanoid => "Spell_Holy_PrayerOfHealing",
        CreatureKind::Undead => "Spell_Shadow_DarkSummoning",
        CreatureKind::Demon => "Spell_Shadow_SummonFelHunter",
        CreatureKind::Elemental => "Spell_Frost_SummonWaterElemental",
        CreatureKind::Giant => "Ability_Racial_Avatar",
        CreatureKind::Dragonkin => "INV_Misc_Head_Dragon_01",
        CreatureKind::Critter => "Spell_Nature_Polymorph",
        CreatureKind::Mechanical => "INV_Gizmo_02",
        CreatureKind::Totem => "Spell_Nature_StoneSkinTotem",
        CreatureKind::NotSpecified => "INV_Misc_QuestionMark",
    }
}

/// Every creature kind, for the tests that hold [`kind_portrait`] to the asset list.
pub const KINDS: [CreatureKind; 11] = [
    CreatureKind::Beast,
    CreatureKind::Dragonkin,
    CreatureKind::Demon,
    CreatureKind::Elemental,
    CreatureKind::Giant,
    CreatureKind::Undead,
    CreatureKind::Humanoid,
    CreatureKind::Critter,
    CreatureKind::Mechanical,
    CreatureKind::Totem,
    CreatureKind::NotSpecified,
];
