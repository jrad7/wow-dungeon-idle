//! Gambit lists, conditions, and target selectors: spec 04 §3.8 and §4.
//!
//! `Condition` and `TargetSelector` are closed (`[COMBAT-070]`,
//! `[COMBAT-071]`).

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::common::Source;
use crate::id::{AbilityId, AuraId, GambitListId};

/// The ability a gambit uses: a content ability or the owner's basic attack.
/// In JSON: an `ability:` id or the string `"basic_attack"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AbilityRef {
    Ability(AbilityId),
    BasicAttack,
}

const BASIC_ATTACK: &str = "basic_attack";

impl Serialize for AbilityRef {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            AbilityRef::Ability(id) => id.serialize(serializer),
            AbilityRef::BasicAttack => serializer.serialize_str(BASIC_ATTACK),
        }
    }
}

impl<'de> Deserialize<'de> for AbilityRef {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = Cow::<'de, str>::deserialize(deserializer)?;
        if s == BASIC_ATTACK {
            return Ok(AbilityRef::BasicAttack);
        }
        AbilityId::new(&s)
            .map(AbilityRef::Ability)
            .map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for AbilityRef {
    fn schema_name() -> Cow<'static, str> {
        "AbilityRef".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let id = generator.subschema_for::<AbilityId>();
        json_schema!({ "anyOf": [ { "const": BASIC_ATTACK }, id ] })
    }
}

/// Whose auras an aura condition inspects.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConditionWho {
    #[serde(rename = "self")]
    SelfUnit,
    Tank,
    AnyAlly,
    AllAllies,
    Target,
    AnyEnemy,
}

/// Which enemy an `enemy_hp_below_bp` condition inspects.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum EnemyWho {
    #[default]
    Any,
    HighestThreat,
}

/// Which allies an `ally_hp_below_bp` condition counts (ADR-0026,
/// provisional): every living ally (the default), the §3.8 tank, or self.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AllyWho {
    #[default]
    AnyAlly,
    Tank,
    #[serde(rename = "self")]
    SelfUnit,
}

impl AllyWho {
    fn is_any_ally(&self) -> bool {
        *self == AllyWho::AnyAlly
    }
}

fn count_one() -> u8 {
    1
}

/// The closed condition library (spec 04 §3.8, `[COMBAT-070]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    Always,
    AllyHpBelowBp {
        bp: i32,
        #[serde(default = "count_one")]
        count: u8,
        /// Whose HP is tested; omitted means `any_ally` (ADR-0026).
        #[serde(default, skip_serializing_if = "AllyWho::is_any_ally")]
        who: AllyWho,
    },
    SelfHpBelowBp {
        bp: i32,
    },
    SelfHpAboveBp {
        bp: i32,
    },
    SelfResourceBelowBp {
        bp: i32,
    },
    SelfResourceAboveBp {
        bp: i32,
    },
    EnemyCountGte {
        n: u8,
    },
    AllyCountGte {
        n: u8,
    },
    AuraMissingOn {
        aura: AuraId,
        who: ConditionWho,
    },
    AuraPresentOn {
        aura: AuraId,
        who: ConditionWho,
    },
    AuraStacksBelow {
        aura: AuraId,
        who: ConditionWho,
        stacks: u8,
    },
    /// A unit `who` names holds a debuff a dispel can (`dispellable: true`)
    /// or cannot (`false`) take off (ADR-0039 (2)).
    AuraHarmfulOn {
        who: ConditionWho,
        dispellable: bool,
    },
    TargetIsCasting,
    IsBossFight,
    /// Some living enemy's current target (spec 04 §3.7
    /// `pick_enemy_target`) is an ally other than self: a loose enemy.
    EnemyNotTargetingSelf,
    CombatTickGte {
        ticks: u32,
    },
    EnemyHpBelowBp {
        bp: i32,
        #[serde(default)]
        who: EnemyWho,
    },
    CooldownReady {
        ability: AbilityId,
    },
    Not(Box<Condition>),
    AllOf(Vec<Condition>),
    AnyOf(Vec<Condition>),
}

/// The closed target selector library (spec 04 §3.8, `[COMBAT-071]`).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TargetSelector {
    #[serde(rename = "self")]
    SelfUnit,
    Tank,
    LowestHpAlly,
    LowestHpAllyBp,
    RandomAlly,
    AuraMissingAlly {
        aura: AuraId,
    },
    AllAllies,
    DeadAlly,
    HighestThreatEnemy,
    LowestHpEnemy,
    HighestHpEnemy,
    RandomEnemy,
    CastingEnemy,
    BossEnemy,
    /// Enemies whose current target is an ally other than self, in
    /// `UnitId` order (the tank's pick-up target).
    EnemyTargetingOther,
    AuraMissingEnemy {
        aura: AuraId,
    },
    AllEnemies,
    EnemiesUpTo {
        n: u8,
    },
}

/// One AI rule. The runtime `GambitSource` is added by the sim; content
/// rules are always `Default` (lists) or `Trait`/`Aura` (injections).
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Gambit {
    pub priority: u16,
    pub condition: Condition,
    pub ability: AbilityRef,
    pub target: TargetSelector,
}

/// A named, ordered gambit list (`gambit:<spec or creature>.default`,
/// `[COMBAT-074]`). Kind `gambit`.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GambitListDef {
    pub id: GambitListId,
    pub gambits: Vec<Gambit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}
