//! Races, traits, and name lists: spec 07 §3.4–3.5 and §4.2–4.5.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::combat::Gambit;
use crate::common::{Faction, Resource, Role, Source};
use crate::id::{AuraId, ClassId, NamesId, RaceId, TraitId};
use crate::tuning::NameRules;

/// Exclusive upper bounds of each appearance field other than gender, for one gender
/// (presentation-only ids). A count `n` allows `0..n`; 0 allows only 0.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct GenderRanges {
    pub skin: u8,
    pub face: u8,
    pub hair_style: u8,
    pub hair_color: u8,
    pub facial_feature: u8,
}

/// The flat form: one set of counts for every gender.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct FlatRanges {
    pub gender: u8,
    pub skin: u8,
    pub face: u8,
    pub hair_style: u8,
    pub hair_color: u8,
    pub facial_feature: u8,
}

/// The per-gender form (ADR-0048 D8): `by_gender[g]` holds gender `g`'s counts, and the validator
/// requires one entry per gender.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct PerGenderRanges {
    pub gender: u8,
    pub by_gender: Vec<GenderRanges>,
}

/// Exclusive upper bounds of each appearance field (presentation-only ids), spec 07 §4.2: either
/// flat, the same counts for both genders, or per gender (`[GUILD-032]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(untagged)]
pub enum AppearanceRanges {
    PerGender(PerGenderRanges),
    Flat(FlatRanges),
}

impl Default for AppearanceRanges {
    fn default() -> Self {
        Self::Flat(FlatRanges::default())
    }
}

impl AppearanceRanges {
    /// How many genders the race offers.
    pub const fn gender(&self) -> u8 {
        match self {
            Self::PerGender(r) => r.gender,
            Self::Flat(r) => r.gender,
        }
    }

    /// The counts for `gender`. A gender past `by_gender` (which the validator refuses) gets all 0.
    pub fn for_gender(&self, gender: u8) -> GenderRanges {
        match self {
            Self::PerGender(r) => r
                .by_gender
                .get(usize::from(gender))
                .copied()
                .unwrap_or_default(),
            Self::Flat(r) => GenderRanges {
                skin: r.skin,
                face: r.face,
                hair_style: r.hair_style,
                hair_color: r.hair_color,
                facial_feature: r.facial_feature,
            },
        }
    }
}

/// Renderer data for a race (opaque to the sim).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct RaceDisplay {
    pub race_id: u32,
    /// The race's portrait per gender, a client texture path each: `[0]` male, `[1]` female
    /// (presentation only; issue #19, the Guild Hall roster). Empty, or one per gender.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub portraits: Vec<String>,
}

/// A playable race (spec 07 §4.2). Kind `race`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RaceDef {
    pub id: RaceId,
    pub name: String,
    pub faction: Faction,
    pub allowed_classes: Vec<ClassId>,
    #[serde(default)]
    pub racial_trait: Option<TraitId>,
    pub names: NamesId,
    pub appearance_ranges: AppearanceRanges,
    pub display: RaceDisplay,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Which generation pool a trait belongs to (spec 07 §3.4 step 6).
#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
pub enum TraitPool {
    Common,
    Rare,
    Racial,
}

/// Who a trait may be rolled for; `None` = no restriction.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct TraitFilter {
    #[serde(default)]
    pub roles: Option<Vec<Role>>,
    #[serde(default)]
    pub classes: Option<Vec<ClassId>>,
    #[serde(default)]
    pub resources: Option<Vec<Resource>>,
}

/// A hero trait or racial (spec 07 §4.3). Kind `trait`.
///
/// `gambit_inject` uses spec 04's `Gambit` shape (`[COMBAT-074]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TraitDef {
    pub id: TraitId,
    pub name: String,
    #[serde(default)]
    pub flavor: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub pool: TraitPool,
    pub gen_weight: u32,
    pub exclusive_group: String,
    #[serde(default)]
    pub aura: Option<AuraId>,
    #[serde(default)]
    pub gambit_inject: Option<Gambit>,
    #[serde(default)]
    pub filter: TraitFilter,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Given names for a race, one list per gender index (spec 07 §4.5).
/// Kind `names`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NamesDef {
    pub id: NamesId,
    pub by_gender: Vec<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// The founded guild's name after the created hero's (stored) name (spec 07
/// §3.2): `"<Name>'s Company"`. The validator requires `guild_name_rules`
/// to admit it for every valid hero name (ADR-0023).
pub const DEFAULT_GUILD_NAME_SUFFIX: &str = "'s Company";

/// The default guild name for a created hero named `hero` (spec 07 §3.2).
pub fn default_guild_name(hero: &str) -> String {
    format!("{hero}{DEFAULT_GUILD_NAME_SUFFIX}")
}

/// Guild name rules (spec 07 §3.8 `RenameGuild`, `[GUILD-002]`):
/// `rules.min..=max` characters in all, words separated by single spaces
/// (none at either end), each word a valid hero name of any length (letters
/// plus at most one `'` or `-`, never at its ends), optionally followed by
/// a possessive `'s` (ADR-0023 1(a)), so every default `"<Name>'s Company"`
/// can be typed back, `"Zul'jin's Company"` included.
pub fn is_valid_guild_name(name: &str, rules: &NameRules) -> bool {
    let len = name.chars().count();
    let word = NameRules {
        min: 1,
        max: u8::MAX,
    };
    let word_ok = |w: &str| {
        is_valid_name(w, &word)
            || w.strip_suffix("'s")
                .is_some_and(|stem| is_valid_name(stem, &word))
    };
    (usize::from(rules.min)..=usize::from(rules.max)).contains(&len) && name.split(' ').all(word_ok)
}

/// Hero name rules (spec 07 §3.2, `[GUILD-002]`): `rules.min..=max`
/// characters, letters only plus at most one `'` or `-`, never at either end.
pub fn is_valid_name(name: &str, rules: &NameRules) -> bool {
    let chars: Vec<char> = name.chars().collect();
    let len_ok = (usize::from(rules.min)..=usize::from(rules.max)).contains(&chars.len());
    let punct = |c: &char| *c == '\'' || *c == '-';
    len_ok
        && chars.iter().all(|c| c.is_alphabetic() || punct(c))
        && chars.iter().filter(|c| punct(c)).count() <= 1
        && !chars.first().is_some_and(punct)
        && !chars.last().is_some_and(punct)
}

#[cfg(test)]
mod tests {
    use super::*;

    // [GUILD-002] hero names: length, letters, one `'` or `-` inside.
    #[test]
    fn hero_name_rule() {
        let r = NameRules { min: 2, max: 12 };
        for ok in ["Al", "Thrall", "Zul'jin", "Mo-ra", "Élise", "Abcdefghijkl"] {
            assert!(is_valid_name(ok, &r), "{ok}");
        }
        for bad in [
            "A",
            "Abcdefghijklm",
            "Zul'ji'n",
            "Mo-r'a",
            "'Ana",
            "Ana-",
            "Ana Bell",
            "R2d2",
            "Ana!",
            "",
        ] {
            assert!(!is_valid_name(bad, &r), "{bad}");
        }
    }

    // [GUILD-002] guild names: 3-24 characters, single spaces between
    // words, each word letters with at most one `'` or `-` inside it plus
    // an optional possessive `'s` (ADR-0023).
    #[test]
    fn guild_name_rule() {
        let r = NameRules { min: 3, max: 24 };
        for ok in [
            "Grom's Company",
            "Abc",
            "The Iron-Hearted Few",
            "Zul'jin Band",
            "Zul'jin's Company",
            "Mo-ra's Company",
            "O'neil's Band",
        ] {
            assert!(is_valid_guild_name(ok, &r), "{ok}");
        }
        for bad in [
            "Ab",
            "A Very Long Guild Name Here",
            " Lead",
            "Trail ",
            "Two  Spaces",
            "Zu'l'jin Band",
            "Zu'l'jin's Company",
            "Zul'jin's's Band",
            "'s Band",
            "Ana-'s Band",
            "Ana's- Band",
            "Guild 7",
            "Co.",
        ] {
            assert!(!is_valid_guild_name(bad, &r), "{bad}");
        }
    }
}
