//! Reference resolution and per-kind content invariants: spec 09 §5
//! stages 3–4 and §9, plus the "Content invariants" sections of specs 04
//! §4.1, 05 §7.1, 06 §5.1, 07 §5.1, 08 §4.6, 11 §4.1, and 13 §7.3.
//!
//! Every check runs even when earlier ones failed, so one load lists every
//! problem (`[ARCH-011]`, `[CONTENT-020]`). Checks that need a missing
//! definition or tuning table skip silently; the missing piece is already
//! reported.

use std::collections::{BTreeMap, BTreeSet};

use crate::abilities::{
    AbilityDef, AuraDef, AuraKind, AuraScope, Effect, Modifier, Scaling, Side, Targeting,
    TriggerEvent, Who,
};
use crate::combat::{AbilityRef, Condition, Gambit};
use crate::common::{ChoiceKind, Faction, Rarity, RarityTable, Role, School};
use crate::db::{PartialTuning, Tables};
use crate::error::{Diagnostics, Severity};
use crate::gambit_rules::{
    CONDITION_DEPTH_MAX, ally_count_problems, condition_depth, depth_message, missing_message,
    not_in_kit_message,
};
use crate::guild::{AppearanceRanges, DEFAULT_GUILD_NAME_SUFFIX, TraitPool, is_valid_name};
use crate::id::{AbilityId, AuraId};
use crate::load::Staging;
use crate::policy::Preference;
use crate::progression::{ArmorType, SlotKind, TalentGrant};
use crate::refs::{HasRefs, at, idx};
use crate::run::{
    BoonCategory, BossNode, Classification, EventCost, EventOption, ModifierEnemies, Node, Outcome,
};
use crate::tuning::{OFFLINE_CAP_HOURS, TuningDef};

/// `[ABIL-013]` default when `tuning:combat` is missing.
const EFFECT_NESTING_DEFAULT: u8 = 3;
/// Spec 05 §7.1.
const CAST_TICKS_MAX: u32 = 100;
const COOLDOWN_TICKS_MAX: u32 = 18_000;
const BP_ONE: i32 = 10_000;
/// `[ABIL-040]` (issue #68): a spec pool's and a class's distinct pool sizes.
const SPEC_POOL_MIN: usize = 8;
const CLASS_POOL_MIN: usize = 10;
/// `[ABIL-062]`.
const HEALER_DIRECT_HEALS_MIN: usize = 2;
/// Spec 07 §5.1.
const NAMES_PER_LIST_MIN: usize = 40;
const COMMON_TRAITS_MIN: usize = 8;
const RARE_TRAITS_MIN: usize = 4;
const ROSTER_CAP_BASE_MIN: u8 = 5;
/// Spec 08 §4.6.
const TALENT_TIER_LEVEL_MAX: u8 = 60;
const TALENTS_PER_TIER: std::ops::RangeInclusive<usize> = 2..=3;
/// Most times a loot reference is processed per hit: vmangos `maxcount`
/// is a u8 (spec 08 §4.6, ADR-0019).
const MAX_REF_COUNT: u16 = 255;
/// Spec 06 §5.1 / 13 §7.3.
const EVENT_OPTIONS: std::ops::RangeInclusive<usize> = 2..=3;
const PACK_UNITS: std::ops::RangeInclusive<usize> = 1..=6;
const SEQUENCE_PACKS: std::ops::RangeInclusive<usize> = 2..=3;
const AUTOSAVE_TICKS_MIN: u32 = 100;
/// The gear set every pack defines (spec 12 `[TEST-043]`).
const GEAR_SET_STARTER: &str = "starter";
/// The tag that marks random-starter-gear items (spec 08 §3.6).
const RANDOM_GEAR_TAG: &str = "random_gear";
/// `[CONTENT-035]` mission bounds (spec 07 §5.1).
const MISSION_HEROES_MAX: u8 = 3;
const MISSION_DURATION_TICKS: std::ops::RangeInclusive<u32> = 600..=36_000;
const BOARD_REFRESH_TICKS_MIN: u32 = 600;

const ALL_CHOICE_KINDS: [ChoiceKind; 8] = [
    ChoiceKind::BoonPick,
    ChoiceKind::EventDecision,
    ChoiceKind::Vendor,
    ChoiceKind::StarterTrait,
    ChoiceKind::Invite,
    ChoiceKind::OfflineRecruit,
    ChoiceKind::TalentPick,
    ChoiceKind::LootRoll,
];

pub(crate) fn check(t: &Tables, tuning: &PartialTuning, staging: &Staging, d: &mut Diagnostics) {
    let mut v = V {
        t,
        tuning,
        staging,
        d,
        referenced: BTreeSet::new(),
    };
    v.references();
    v.classes_and_specs();
    v.abilities();
    v.auras();
    v.gambit_lists();
    v.races();
    v.names();
    v.traits();
    v.boons();
    v.modifiers();
    v.talents();
    v.policies();
    v.dungeons();
    v.packs();
    v.events();
    v.creatures();
    v.loot();
    v.items();
    v.missions();
    v.tuning_tables();
    v.tags();
    v.unused();
}

struct V<'a> {
    t: &'a Tables,
    tuning: &'a PartialTuning,
    staging: &'a Staging,
    d: &'a mut Diagnostics,
    /// Every id some definition refers to.
    referenced: BTreeSet<String>,
}

fn f(s: impl Into<String>) -> Option<String> {
    Some(s.into())
}

impl V<'_> {
    #[cfg_attr(test, track_caller)]
    fn push(&mut self, sev: Severity, id: &str, field: Option<String>, msg: impl Into<String>) {
        let file = self.staging.file_of(id).to_owned();
        self.d.push(sev, &file, Some(id), field, msg);
    }

    #[cfg_attr(test, track_caller)]
    fn err(&mut self, id: &str, field: Option<String>, msg: impl Into<String>) {
        self.push(Severity::Error, id, field, msg);
    }

    #[cfg_attr(test, track_caller)]
    fn warn(&mut self, id: &str, field: Option<String>, msg: impl Into<String>) {
        self.push(Severity::Warning, id, field, msg);
    }

    /// A problem that belongs to no single item (`file` is a pack path).
    #[cfg_attr(test, track_caller)]
    fn err_file(&mut self, file: &str, msg: impl Into<String>) {
        self.d.push(Severity::Error, file, None, None, msg);
    }

    /// The file holding the definitions of a kind, for set-level errors.
    fn kind_file(&self, ids: impl IntoIterator<Item = impl AsRef<str>>, fallback: &str) -> String {
        ids.into_iter().next().map_or_else(
            || fallback.to_owned(),
            |id| self.staging.file_of(id.as_ref()).to_owned(),
        )
    }

    fn exists(&self, kind: &str, id: &str) -> bool {
        self.t.exists(kind, id)
    }

    // --- stage 3: references -------------------------------------------

    /// Every reference resolves (spec 09 §9); specs' references are
    /// checked through their class.
    fn references(&mut self) {
        let t = self.t;
        let mut all: Vec<(String, crate::refs::Refs)> = Vec::new();
        macro_rules! collect {
            ($($field:ident: $marker:ident => $def:ty;)*) => {
                $( for (k, def) in t.$field.iter() {
                    all.push((t.$field.id_of(k).to_owned(), def.collect_refs()));
                } )*
            };
        }
        crate::db::for_each_table_kind!(collect);
        if let Some(sc) = &self.tuning.stat_conversion {
            let def = TuningDef::StatConversion(sc.clone());
            all.push(("tuning:stat_conversion".to_owned(), def.collect_refs()));
        }
        if let Some(gp) = &self.tuning.gear_presets {
            let def = TuningDef::GearPresets(gp.clone());
            all.push(("tuning:gear_presets".to_owned(), def.collect_refs()));
        }
        for (owner, refs) in all {
            for r in refs.list {
                self.referenced.insert(r.id.clone());
                if !self.exists(r.kind, &r.id) && !self.staging.broken.contains(&r.id) {
                    self.err(&owner, f(r.field), missing_message(&r.id));
                }
            }
        }
    }

    // --- spec 04 §4.1, 05 §6 (kits) ------------------------------------

    fn classes_and_specs(&mut self) {
        let t = self.t;
        let level_cap = self.tuning.progression.as_ref().map(|p| p.level_cap);
        for (ck, class) in t.classes.iter() {
            let cid = t.classes.id_of(ck);
            self.basic_attack(cid, "basic_attack", &class.basic_attack);
            // Base-stat rows cover 1..=level_cap with non-decreasing health.
            let mut by_level: BTreeMap<u8, u32> = BTreeMap::new();
            for (i, row) in class.base_stats.iter().enumerate() {
                if by_level.insert(row.level, row.stats.health).is_some() {
                    self.err(
                        cid,
                        f(idx("", "base_stats", i)),
                        format!("level {} appears twice", row.level),
                    );
                }
            }
            if let Some(cap) = level_cap {
                let missing: Vec<String> = (1..=cap)
                    .filter(|l| !by_level.contains_key(l))
                    .map(|l| l.to_string())
                    .collect();
                if !missing.is_empty() {
                    self.err(
                        cid,
                        f("base_stats"),
                        format!(
                            "no row for level(s) {} (rows must cover 1..={cap})",
                            missing.join(", ")
                        ),
                    );
                }
            }
            let mut prev: Option<(u8, u32)> = None;
            for (&level, &health) in &by_level {
                if let Some((pl, ph)) = prev
                    && health < ph
                {
                    self.err(
                        cid,
                        f("base_stats"),
                        format!(
                            "health drops from {ph} at level {pl} to {health} at level {level}"
                        ),
                    );
                }
                prev = Some((level, health));
            }
            if class.specs.is_empty() {
                self.err(cid, f("specs"), "a class needs at least one spec");
            }
        }
        // `[ABIL-040]`: the distinct abilities of each class's spec pools.
        let mut class_pools: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (sk, spec) in t.specs.iter() {
            let sid = t.specs.id_of(sk);
            let class = t.get(t.spec_class(sk));
            let cid = t.classes.id_of(t.spec_class(sk));
            class_pools
                .entry(cid)
                .or_default()
                .extend(spec.kit.iter().map(AbilityId::as_str));
            if let Some(ba) = &spec.basic_attack {
                self.basic_attack(sid, "basic_attack", ba);
            }
            if let Some(art) = &spec.art {
                self.client_texture(sid, "art", art);
            }
            let basic = spec.basic_attack.as_ref().unwrap_or(&class.basic_attack);
            // [COMBAT-010] exactly one stat_conversion group.
            if let Some(sc) = &self.tuning.stat_conversion {
                let by_spec: Vec<&String> = sc
                    .groups
                    .iter()
                    .filter(|(_, g)| g.specs.iter().any(|s| s.as_str() == sid))
                    .map(|(n, _)| n)
                    .collect();
                let by_class: Vec<&String> = sc
                    .groups
                    .iter()
                    .filter(|(_, g)| g.classes.iter().any(|c| c.as_str() == cid))
                    .map(|(n, _)| n)
                    .collect();
                let groups = if by_spec.is_empty() {
                    &by_class
                } else {
                    &by_spec
                };
                if groups.len() != 1 {
                    let names: Vec<&str> = groups.iter().map(|s| s.as_str()).collect();
                    self.err(sid, None, format!(
                        "must match exactly one tuning:stat_conversion group (by spec, else by class); matches {} [COMBAT-010]",
                        if names.is_empty() { "none".to_owned() } else { names.join(", ") }
                    ));
                }
            }
            // Kit: the abilities a hero of this spec can ever use.
            let kit = t.usable_abilities(sid, &spec.kit, basic);
            self.gambits_in_kit(sid, "gambits", spec.gambits.as_str(), &kit);
            self.kit_invariants(sid, spec.role, &spec.kit, basic);
            self.core_invariants(sid, spec.role, &spec.kit, &spec.core);
        }
        for (cid, pool) in class_pools {
            if pool.len() < CLASS_POOL_MIN {
                self.err(
                    cid,
                    f("specs"),
                    format!(
                        "the spec pools hold {} distinct abilities; a class needs at least {CLASS_POOL_MIN} [ABIL-040]",
                        pool.len()
                    ),
                );
            }
        }
    }

    /// `[ABIL-062]` (issue #68): `core` is a non-empty subset of the pool; a Tank's
    /// core is exactly its one taunt, a Healer's holds only direct heals (≥2).
    fn core_invariants(&mut self, sid: &str, role: Role, kit: &[AbilityId], core: &[AbilityId]) {
        if core.is_empty() {
            self.err(
                sid,
                f("core"),
                "must list at least one pool ability [ABIL-062]",
            );
            return;
        }
        for (i, id) in core.iter().enumerate() {
            if !kit.contains(id) {
                self.err(
                    sid,
                    f(idx("", "core", i)),
                    format!("`{id}` is not in the spec's kit (pool) [ABIL-062]"),
                );
            } else if core[..i].contains(id) {
                self.err(
                    sid,
                    f(idx("", "core", i)),
                    format!("`{id}` is listed twice [ABIL-062]"),
                );
            }
        }
        let defs: Vec<(usize, &AbilityDef)> = core
            .iter()
            .enumerate()
            .filter_map(|(i, id)| self.t.by_id(id).map(|a| (i, a)))
            .collect();
        match role {
            Role::Tank => {
                let taunts: Vec<&AbilityId> = kit
                    .iter()
                    .filter(|id| self.t.by_id(*id).is_some_and(is_taunt))
                    .collect();
                if taunts.len() == 1 && core != [taunts[0].clone()] {
                    self.err(
                        sid,
                        f("core"),
                        format!(
                            "a tank's core is exactly its taunt `{}` [ABIL-062]",
                            taunts[0]
                        ),
                    );
                }
            }
            Role::Healer => {
                for &(i, a) in &defs {
                    if !is_direct_heal(a) {
                        self.err(sid, f(idx("", "core", i)), format!(
                            "`{}` is not a direct heal (single-ally target, heal effect); a healer's core holds only direct heals [ABIL-062]",
                            core[i]
                        ));
                    }
                }
                if core.len() < HEALER_DIRECT_HEALS_MIN {
                    self.err(sid, f("core"), format!(
                        "a healer's core needs at least {HEALER_DIRECT_HEALS_MIN} direct heals; has {} [ABIL-062]",
                        core.len()
                    ));
                }
            }
            Role::Dps => {}
        }
    }

    /// `[ABIL-031]`: cost 0, cast 0, cooldown 0, one `Damage` effect.
    fn basic_attack(&mut self, owner: &str, field: &str, id: &AbilityId) {
        let Some(a) = self.t.by_id(id) else { return };
        let damage = a
            .effects
            .iter()
            .filter(|e| matches!(e, Effect::Damage { .. }))
            .count();
        if a.cost.amount != 0
            || a.cost.percent_bp != 0
            || a.cast_ticks != 0
            || a.cooldown_ticks != 0
            || damage != 1
        {
            self.err(owner, f(field), format!(
                "basic attack `{id}` must have no cost, cast time, or cooldown and exactly one damage effect [ABIL-031]"
            ));
        }
    }

    /// Spec 04 §4.1: every gambit's ability is in the owner's kit.
    fn gambits_in_kit(&mut self, owner: &str, field: &str, list: &str, kit: &BTreeSet<&str>) {
        let t = self.t;
        let Some(key) = t.gambits.key_str(list) else {
            return;
        };
        for (i, g) in t.get(key).gambits.iter().enumerate() {
            if let AbilityRef::Ability(a) = &g.ability
                && !kit.contains(a.as_str())
            {
                self.err(
                    owner,
                    f(field),
                    format!("{list} gambits[{i}] {}", not_in_kit_message(a.as_str())),
                );
            }
        }
    }

    /// `[ABIL-040]` (issue #68): pool size, no basic attack, no duplicate,
    /// unlocks by the level cap, a tank's one taunt. Healer heals are core's
    /// rule (`[ABIL-062]`, `core_invariants`).
    fn kit_invariants(&mut self, sid: &str, role: Role, kit: &[AbilityId], basic: &AbilityId) {
        let distinct: BTreeSet<&AbilityId> = kit.iter().collect();
        if distinct.len() < SPEC_POOL_MIN {
            self.err(
                sid,
                f("kit"),
                format!(
                    "the pool has {} distinct abilities; a spec needs at least {SPEC_POOL_MIN} [ABIL-040]",
                    distinct.len()
                ),
            );
        }
        // Pool abilities unlock by the tuning level cap (spec 05 §6, issue
        // #31), so raising the cap needs no code change.
        let level_cap = self.tuning.progression.as_ref().map(|p| p.level_cap);
        for (i, id) in kit.iter().enumerate() {
            if id == basic {
                self.err(
                    sid,
                    f(idx("", "kit", i)),
                    format!("`{id}` is the basic attack, which is in no pool [ABIL-040]"),
                );
            } else if kit[..i].contains(id) {
                self.err(
                    sid,
                    f(idx("", "kit", i)),
                    format!("`{id}` is listed twice [ABIL-040]"),
                );
            }
            if let (Some(cap), Some(a)) = (level_cap, self.t.by_id(id))
                && a.unlock_level > cap
            {
                self.err(sid, f(idx("", "kit", i)), format!(
                    "`{id}` unlocks at level {}; pool abilities unlock by the level cap {cap} [ABIL-040]",
                    a.unlock_level
                ));
            }
        }
        if role == Role::Tank {
            let taunts = kit
                .iter()
                .filter(|id| self.t.by_id(*id).is_some_and(is_taunt))
                .count();
            if taunts != 1 {
                self.err(
                    sid,
                    f("kit"),
                    format!(
                        "a tank's pool needs exactly one taunt ability; has {taunts} [ABIL-040]"
                    ),
                );
            }
        }
    }

    // --- spec 05 §7.1 ----------------------------------------------------

    fn effect_nesting_max(&self) -> u8 {
        self.tuning
            .combat
            .as_ref()
            .map_or(EFFECT_NESTING_DEFAULT, |c| c.effect_nesting_max)
    }

    fn abilities(&mut self) {
        let t = self.t;
        let nesting = self.effect_nesting_max();
        for (k, a) in t.abilities.iter() {
            let id = t.abilities.id_of(k);
            if a.effects.is_empty() {
                self.err(id, f("effects"), "an ability needs at least one effect");
            }
            if a.cast_ticks > CAST_TICKS_MAX {
                self.err(
                    id,
                    f("cast_ticks"),
                    format!("{} > {CAST_TICKS_MAX}", a.cast_ticks),
                );
            }
            if a.cooldown_ticks > COOLDOWN_TICKS_MAX {
                self.err(
                    id,
                    f("cooldown_ticks"),
                    format!("{} > {COOLDOWN_TICKS_MAX}", a.cooldown_ticks),
                );
            }
            if let Targeting::PrimaryPlusAdjacent { n: 0, .. } = a.targeting {
                self.err(
                    id,
                    f("targeting.primary_plus_adjacent.n"),
                    "must be >= 1; a lone target is `single` [ABIL-034]",
                );
            }
            if a.cost.amount < 0 {
                self.err(id, f("cost.amount"), "cost must be >= 0");
            }
            if !(0..=BP_ONE).contains(&a.cost.percent_bp) {
                self.err(id, f("cost.percent_bp"), "must be in 0..=10000");
            }
            if !(0..BP_ONE).contains(&a.atb_reset_bp) {
                self.err(id, f("atb_reset_bp"), "must be in 0..10000");
            }
            self.effects(id, "effects", &a.effects, nesting, false);
        }
    }

    /// Nesting depth (`[ABIL-013]`), `Chance` bounds, and conditions.
    /// `attacker`: the list runs in an `on_hit`/`on_damaged` trigger, the
    /// only place `Who::Attacker` names a unit (`[ABIL-061]`).
    fn effects(
        &mut self,
        owner: &str,
        field: &str,
        effects: &[Effect],
        nesting: u8,
        attacker: bool,
    ) {
        for (i, e) in effects.iter().enumerate() {
            let path = idx("", field, i);
            let mut names_attacker = false;
            visit_effects(std::slice::from_ref(e), &mut |inner| {
                names_attacker |= whos(inner).contains(&Who::Attacker);
            });
            if names_attacker && !attacker {
                self.err(
                    owner,
                    f(path.clone()),
                    "`attacker` names a unit only in an on_hit or on_damaged trigger [ABIL-061]",
                );
            }
            if effect_depth(e) > usize::from(nesting) {
                self.err(
                    owner,
                    f(path.clone()),
                    format!("chance/conditional nested deeper than {nesting} [ABIL-013]"),
                );
            }
            self.walk_effect(owner, &path, e);
        }
    }

    fn walk_effect(&mut self, owner: &str, path: &str, e: &Effect) {
        match e {
            Effect::Chance { bp, then } => {
                if !(0..=BP_ONE).contains(bp) {
                    self.err(owner, f(at(path, "chance.bp")), "must be in 0..=10000");
                }
                for (i, inner) in then.iter().enumerate() {
                    self.walk_effect(owner, &idx(path, "chance.then", i), inner);
                }
            }
            Effect::Conditional {
                condition,
                then,
                otherwise,
            } => {
                self.condition(owner, &at(path, "conditional.condition"), condition);
                for (i, inner) in then.iter().enumerate() {
                    self.walk_effect(owner, &idx(path, "conditional.then", i), inner);
                }
                for (i, inner) in otherwise.iter().enumerate() {
                    self.walk_effect(owner, &idx(path, "conditional.otherwise", i), inner);
                }
            }
            // ADR-0028: a `Permanent` aura is attached at unit build from
            // its source (talent, trait, racial, rarity, item); an in-combat
            // `ApplyAura` (ability, trigger, periodic) would refresh it under
            // a new source. Run auras are not effects: `run_aura_sources`.
            Effect::ApplyAura { aura, .. } => {
                if let Some(key) = self.t.auras.key_str(aura.as_str())
                    && self.t.auras.get(key).scope == AuraScope::Permanent
                {
                    self.err(
                        owner,
                        f(at(path, "apply_aura.aura")),
                        format!("`{aura}` has scope `permanent`; a permanent aura is granted at unit build, never applied in combat (ADR-0028, [ABIL-023])"),
                    );
                }
            }
            _ => {}
        }
    }

    fn condition(&mut self, owner: &str, path: &str, c: &Condition) {
        if condition_depth(c) > CONDITION_DEPTH_MAX {
            self.err(owner, f(path), depth_message());
        }
        for (field, msg) in ally_count_problems(c, path) {
            self.err(owner, f(field), msg);
        }
    }

    fn gambit(&mut self, owner: &str, path: &str, g: &Gambit) {
        self.condition(owner, &at(path, "condition"), &g.condition);
    }

    /// `[ABIL-028]`: the holder is on the unit all fight, so the aura it holds
    /// never outlives it, and the aura held has one thing that ends it.
    fn while_ally_below(&mut self, id: &str, holder: &AuraDef, path: &str, bp: i32, aura: &AuraId) {
        let t = self.t;
        let field = |name: &str| f(at(path, &format!("while_ally_below.{name}")));
        if !(1..BP_ONE).contains(&bp) {
            self.err(id, field("bp"), "must be in 1..10000");
        }
        if holder.scope != AuraScope::Permanent {
            self.err(
                id,
                field("aura"),
                "only a permanent aura may hold one [ABIL-028]",
            );
        }
        // An unresolved id is the reference check's error.
        let Some(key) = t.auras.key_str(aura.as_str()) else {
            return;
        };
        let def = t.auras.get(key);
        if def.scope != AuraScope::Combat || def.duration_ticks.is_some() {
            self.err(
                id,
                field("aura"),
                format!("`{aura}` must be scope combat with no duration [ABIL-028]"),
            );
        }
        if def
            .modifiers
            .iter()
            .any(|m| matches!(m, Modifier::WhileAllyBelow { .. }))
        {
            self.err(
                id,
                field("aura"),
                format!("`{aura}` holds another aura; one level only [ABIL-028]"),
            );
        }
    }

    fn auras(&mut self) {
        let t = self.t;
        let nesting = self.effect_nesting_max();
        let periodic_min = self
            .tuning
            .combat
            .as_ref()
            .map(|c| c.periodic_min_every_ticks);
        let groups: Option<BTreeSet<&str>> = self.tuning.tags.as_ref().map(|tags| {
            tags.known_tags
                .iter()
                .chain(&tags.party_groups)
                .map(String::as_str)
                .collect()
        });
        // `[ABIL-028]` the engine ends these, so they need no end of their own.
        let held: BTreeSet<&str> = t
            .auras
            .iter()
            .flat_map(|(_, a)| &a.modifiers)
            .filter_map(|m| match m {
                Modifier::WhileAllyBelow { aura, .. } => Some(aura.as_str()),
                _ => None,
            })
            .collect();
        for (k, a) in t.auras.iter() {
            let id = t.auras.id_of(k);
            match a.duration_ticks {
                Some(0) => self.err(
                    id,
                    f("duration_ticks"),
                    "must be > 0, or omitted for until-scope-end",
                ),
                None if a.scope == AuraScope::Combat
                    && !self_terminating(a)
                    && !held.contains(id) =>
                {
                    self.warn(
                    id,
                    f("duration_ticks"),
                        "combat-scoped aura with no duration and no on_hp_below_bp/absorb to end it",
                    )
                }
                _ => {}
            }
            if a.max_stacks < 1 {
                self.err(id, f("max_stacks"), "must be >= 1");
            }
            if let Some(p) = &a.periodic {
                if let Some(min) = periodic_min
                    && p.every_ticks < min
                {
                    self.err(
                        id,
                        f("periodic.every_ticks"),
                        format!(
                            "{} < tuning:combat periodic_min_every_ticks ({min})",
                            p.every_ticks
                        ),
                    );
                }
                self.effects(id, "periodic.effects", &p.effects, nesting, false);
            }
            // ADR-0028: a `Permanent` instance is never removed, so a group
            // shared with a non-permanent aura could not keep `[ABIL-022]`'s
            // no-stacking rule.
            if a.scope == AuraScope::Permanent && a.unique_group.is_some() {
                self.err(
                    id,
                    f("unique_group"),
                    "a `permanent` aura cannot have a unique_group (ADR-0028, [ABIL-022])",
                );
            }
            if let (Some(group), Some(known)) = (&a.unique_group, &groups)
                && !known.contains(group.as_str())
            {
                self.err(
                    id,
                    f("unique_group"),
                    format!("`{group}` is not listed in tuning:tags known_tags or party_groups"),
                );
            }
            // An aura's shield is one pool (`AuraInstance.absorb_left`), drained
            // by any hit its school covers, so its `Absorb` modifiers must
            // share one school (spec 05 §4, §10 Q2).
            let mut absorb_school: Option<(usize, Option<School>)> = None;
            for (i, m) in a.modifiers.iter().enumerate() {
                let path = idx("", "modifiers", i);
                if let Modifier::Absorb { school, .. } = m {
                    match absorb_school {
                        None => absorb_school = Some((i, *school)),
                        Some((first, s)) if s != *school => self.err(
                            id,
                            f(at(&path, "absorb.school")),
                            format!(
                                "absorbs {} but modifiers[{first}] absorbs {}; an aura's shield is one pool, so its absorbs share one school",
                                school_name(*school),
                                school_name(s)
                            ),
                        ),
                        Some(_) => {}
                    }
                }
                match m {
                    Modifier::Absorb {
                        amount,
                        coef_bp,
                        scaling,
                        ..
                    } => {
                        if *amount <= 0 {
                            self.err(id, f(at(&path, "absorb.amount")), "must be > 0");
                        }
                        if *coef_bp < 0 {
                            self.err(id, f(at(&path, "absorb.coef_bp")), "must be >= 0");
                        }
                        if (*coef_bp != 0) != (*scaling != Scaling::None) {
                            self.err(
                                id,
                                f(at(&path, "absorb.scaling")),
                                "coef_bp and scaling come together: both set, or neither",
                            );
                        }
                    }
                    Modifier::Gambit { gambit, .. } => {
                        self.gambit(id, &at(&path, "gambit.gambit"), gambit)
                    }
                    Modifier::ResourceGain { bp, .. } => {
                        if *bp < -BP_ONE {
                            self.err(
                                id,
                                f(at(&path, "resource_gain.bp")),
                                "must be >= -10000 [COMBAT-042]",
                            );
                        }
                    }
                    Modifier::WhileAllyBelow { bp, aura } => {
                        self.while_ally_below(id, a, &path, *bp, aura)
                    }
                    _ => {}
                }
            }
            for (i, tr) in a.triggers.iter().enumerate() {
                let path = idx("", "triggers", i);
                if !(0..=BP_ONE).contains(&tr.chance_bp) {
                    self.err(id, f(at(&path, "chance_bp")), "must be in 0..=10000");
                }
                if let TriggerEvent::OnHpBelowBp { bp } = tr.on
                    && !(1..BP_ONE).contains(&bp)
                {
                    self.err(
                        id,
                        f(at(&path, "on.on_hp_below_bp.bp")),
                        "must be in 1..10000",
                    );
                }
                let attacker = matches!(
                    tr.on,
                    TriggerEvent::OnHit { .. } | TriggerEvent::OnDamaged { .. }
                );
                self.effects(id, &at(&path, "effects"), &tr.effects, nesting, attacker);
            }
        }
        self.party_buff_groups();
        self.permanent_sources();
        self.run_aura_sources();
    }

    /// `[ABIL-023]`: talents, traits, and item equips grant `Permanent`
    /// auras. The sim attaches them at unit build and keeps every
    /// `Permanent` instance out of removal, `unique_group` replacement by a
    /// non-permanent aura, and the instance cap, so a granted aura of
    /// another scope would be removable (or a removable aura permanent).
    fn permanent_sources(&mut self) {
        let t = self.t;
        let mut granted: Vec<(&str, &str, &str)> = Vec::new();
        for (k, tal) in t.talents.iter() {
            if let TalentGrant::Aura(a) = &tal.grant {
                granted.push((t.talents.id_of(k), "grant.aura", a.as_str()));
            }
        }
        for (k, tr) in t.traits.iter() {
            if let Some(a) = &tr.aura {
                granted.push((t.traits.id_of(k), "aura", a.as_str()));
            }
        }
        for (k, item) in t.items.iter() {
            if let Some(a) = &item.on_equip_aura {
                granted.push((t.items.id_of(k), "on_equip_aura", a.as_str()));
            }
        }
        for (owner, field, aura) in granted {
            let Some(key) = t.auras.key_str(aura) else {
                continue;
            };
            if t.auras.get(key).scope != AuraScope::Permanent {
                self.err(
                    owner,
                    f(field),
                    format!("`{aura}` must have scope `permanent` (talent, trait, and item auras are recomposed from their source, [ABIL-023])"),
                );
            }
        }
    }

    /// ADR-0033, ADR-0036: the aura of a boon, a run modifier, a consumable,
    /// or an event's `apply_aura` outcome is never `Permanent`, because combat
    /// setup puts it on a unit through the in-combat apply path (spec 04
    /// §3.11): a hero's run aura when it has no carried state (later fights
    /// mirror that state), and `on_enemies` on creatures every fight. A
    /// boon's `downside` goes on the same list as its `aura`, and every
    /// outcome scope (`party`, `run`, `member`) goes on a run aura list.
    ///
    /// All of these but the run modifier's are kept on such a list between
    /// fights, where INV-AURA rejects a `Combat` aura, so they are not
    /// `Combat` either. `on_party` and `on_enemies` may be: they are read each
    /// fight and kept on no list, and combat setup gives no `Combat` aura to a
    /// hero carried dead.
    fn run_aura_sources(&mut self) {
        let t = self.t;
        // (owner, field, aura, kept between fights)
        let mut given: Vec<(&str, String, &str, bool)> = Vec::new();
        for (k, b) in t.boons.iter() {
            let id = t.boons.id_of(k);
            given.push((id, "aura".to_owned(), b.aura.as_str(), true));
            if let Some(a) = &b.downside {
                given.push((id, "downside".to_owned(), a.as_str(), true));
            }
        }
        for (k, m) in t.modifiers.iter() {
            let id = t.modifiers.id_of(k);
            if let Some(a) = &m.on_party {
                given.push((id, "on_party".to_owned(), a.as_str(), false));
            }
            if let Some(a) = &m.on_enemies {
                given.push((id, "on_enemies".to_owned(), a.as_str(), false));
            }
        }
        for (k, item) in t.items.iter() {
            if let Some(a) = &item.on_use_aura {
                given.push((t.items.id_of(k), "on_use_aura".to_owned(), a.as_str(), true));
            }
        }
        for (k, ev) in t.events.iter() {
            let id = t.events.id_of(k);
            for (i, opt) in ev.options.iter().enumerate() {
                let path = idx("", "options", i);
                for (j, w) in opt.outcomes.iter().enumerate() {
                    let out = idx(&path, "outcomes", j);
                    for (n, act) in w.actions.iter().enumerate() {
                        if let Outcome::ApplyAura { aura, .. } = act {
                            let field = at(&idx(&out, "do", n), "apply_aura.aura");
                            given.push((id, field, aura.as_str(), true));
                        }
                    }
                }
            }
        }
        for (owner, field, aura, kept) in given {
            let Some(key) = t.auras.key_str(aura) else {
                continue;
            };
            let scope = t.auras.get(key).scope;
            if scope == AuraScope::Permanent {
                self.err(
                    owner,
                    f(field),
                    format!("`{aura}` has scope `permanent`; combat setup applies the aura of a boon, run modifier, consumable, or event outcome through the in-combat path (ADR-0033, [ABIL-023])"),
                );
            } else if kept && scope == AuraScope::Combat {
                self.err(
                    owner,
                    f(field),
                    format!("`{aura}` has scope `combat`; the aura of a boon, consumable, or event outcome is kept between fights, so it needs scope `run` (ADR-0033, ADR-0036, [ABIL-023])"),
                );
            }
        }
    }

    /// `[ABIL-041]`: a buff a hero kit applies to the whole party declares
    /// a `unique_group` from `tuning:tags` `party_groups`.
    fn party_buff_groups(&mut self) {
        let t = self.t;
        let Some(tags) = &self.tuning.tags else {
            return;
        };
        let mut buffs: BTreeSet<&str> = BTreeSet::new();
        for (_, spec) in t.specs.iter() {
            for a in spec.kit.iter().filter_map(|id| t.by_id(id)) {
                let party_target = matches!(
                    a.targeting,
                    Targeting::Side {
                        side: Side::Allies,
                        ..
                    } | Targeting::PrimaryPlusAdjacent {
                        side: Side::Allies,
                        ..
                    }
                );
                visit_effects(&a.effects, &mut |e| {
                    if let Effect::ApplyAura { aura, on, .. } = e
                        && (*on == Who::AllAllies || (party_target && *on == Who::Target))
                    {
                        buffs.insert(aura.as_str());
                    }
                });
            }
        }
        for aura_id in buffs {
            let Some(key) = t.auras.key_str(aura_id) else {
                continue;
            };
            let aura = t.get(key);
            if aura.kind != AuraKind::Buff {
                continue;
            }
            let ok = aura
                .unique_group
                .as_ref()
                .is_some_and(|g| tags.party_groups.contains(g));
            if !ok {
                self.err(aura_id, f("unique_group"), format!(
                    "party buff needs a unique_group from tuning:tags party_groups ({}) [ABIL-041]",
                    tags.party_groups.join(", ")
                ));
            }
        }
    }

    fn gambit_lists(&mut self) {
        let t = self.t;
        for (k, list) in t.gambits.iter() {
            let id = t.gambits.id_of(k);
            let mut seen = BTreeMap::new();
            for (i, g) in list.gambits.iter().enumerate() {
                let path = idx("", "gambits", i);
                self.gambit(id, &path, g);
                if let Some(first) = seen.insert(g.priority, i) {
                    self.warn(
                        id,
                        f(at(&path, "priority")),
                        format!("priority {} is also used by gambits[{first}]", g.priority),
                    );
                }
            }
        }
    }

    // --- spec 07 §5.1 ----------------------------------------------------

    fn races(&mut self) {
        let t = self.t;
        let mut racial_owner: BTreeMap<&str, &str> = BTreeMap::new();
        let mut coverage: BTreeSet<(Faction, Role)> = BTreeSet::new();
        for (k, race) in t.races.iter() {
            let id = t.races.id_of(k);
            if race.allowed_classes.is_empty() {
                self.err(id, f("allowed_classes"), "a race needs at least one class");
            }
            // [GUILD-032] One set of counts per gender the race offers.
            if let AppearanceRanges::PerGender(r) = &race.appearance_ranges
                && r.by_gender.len() != usize::from(r.gender)
            {
                self.err(
                    id,
                    f("appearance_ranges.by_gender"),
                    format!(
                        "{} entries for {} genders; needs one per gender",
                        r.by_gender.len(),
                        r.gender
                    ),
                );
            }
            // [CONTENT-022] Display art: empty, or one client texture per gender.
            let portraits = &race.display.portraits;
            if !portraits.is_empty()
                && portraits.len() != usize::from(race.appearance_ranges.gender())
            {
                self.err(
                    id,
                    f("display.portraits"),
                    format!(
                        "{} portraits for {} genders; needs none or one per gender",
                        portraits.len(),
                        race.appearance_ranges.gender()
                    ),
                );
            }
            for (i, path) in portraits.iter().enumerate() {
                self.client_texture(id, &idx("display", "portraits", i), path);
            }
            match &race.racial_trait {
                None => self.err(
                    id,
                    f("racial_trait"),
                    "every race has exactly one racial trait (spec 07 §5.1)",
                ),
                Some(tr) => {
                    if let Some(def) = t.by_id(tr)
                        && def.pool != TraitPool::Racial
                    {
                        self.err(
                            id,
                            f("racial_trait"),
                            format!("`{tr}` is not in pool `racial`"),
                        );
                    }
                    if let Some(other) = racial_owner.insert(tr.as_str(), id) {
                        self.err(
                            id,
                            f("racial_trait"),
                            format!("`{tr}` is also the racial of {other}"),
                        );
                    }
                }
            }
            for class in race.allowed_classes.iter().filter_map(|c| t.by_id(c)) {
                // Generation draws specs by `gen_weight` (spec 07 §3.4
                // step 2), so a weight-0 spec cannot fill its role.
                for spec in class.specs.iter().filter(|s| s.gen_weight > 0) {
                    coverage.insert((race.faction, spec.role));
                }
            }
        }
        let file = self.kind_file(t.races.ids(), "races.json");
        for faction in [Faction::Alliance, Faction::Horde] {
            for role in [Role::Tank, Role::Healer] {
                if !coverage.contains(&(faction, role)) {
                    self.err_file(&file, format!(
                        "no {faction:?} race can play a {role:?} spec; each faction needs one (spec 07 §5.1)"
                    ));
                }
            }
        }
    }

    fn names(&mut self) {
        let t = self.t;
        let rules = self.tuning.guild.as_ref().map(|g| g.name_rules.clone());
        for (k, names) in t.names.iter() {
            let id = t.names.id_of(k);
            if names.by_gender.is_empty() {
                self.err(id, f("by_gender"), "needs at least one name list");
            }
            for (g, list) in names.by_gender.iter().enumerate() {
                let path = idx("", "by_gender", g);
                if list.len() < NAMES_PER_LIST_MIN {
                    self.err(
                        id,
                        f(path.clone()),
                        format!(
                            "{} names; each list needs at least {NAMES_PER_LIST_MIN}",
                            list.len()
                        ),
                    );
                }
                if let Some(rules) = &rules {
                    for (i, name) in list.iter().enumerate() {
                        if !is_valid_name(name, rules) {
                            self.err(
                                id,
                                f(format!("{path}[{i}]")),
                                format!("`{name}` is not a valid hero name (spec 07 §3.2)"),
                            );
                        }
                    }
                }
            }
        }
    }

    fn traits(&mut self) {
        let t = self.t;
        let (mut common, mut rare) = (0, 0);
        for (k, tr) in t.traits.iter() {
            let id = t.traits.id_of(k);
            if tr.aura.is_none() && tr.gambit_inject.is_none() {
                self.err(id, None, "a trait needs an `aura` or a `gambit_inject`");
            }
            if tr.gen_weight == 0 {
                self.err(id, f("gen_weight"), "must be > 0");
            }
            if tr.exclusive_group.is_empty() {
                self.err(id, f("exclusive_group"), "must not be empty");
            }
            if let Some(g) = &tr.gambit_inject {
                self.gambit(id, "gambit_inject", g);
            }
            match tr.pool {
                TraitPool::Common => common += 1,
                TraitPool::Rare => rare += 1,
                TraitPool::Racial => {}
            }
        }
        let file = self.kind_file(t.traits.ids(), "traits.json");
        if common < COMMON_TRAITS_MIN {
            self.err_file(
                &file,
                format!(
                    "{common} `common` traits; needs at least {COMMON_TRAITS_MIN} (spec 07 §5.1)"
                ),
            );
        }
        if rare < RARE_TRAITS_MIN {
            self.err_file(
                &file,
                format!("{rare} `rare` traits; needs at least {RARE_TRAITS_MIN} (spec 07 §5.1)"),
            );
        }
    }

    // --- spec 06 §5.1 ----------------------------------------------------

    fn boons(&mut self) {
        let t = self.t;
        for (k, b) in t.boons.iter() {
            let id = t.boons.id_of(k);
            if b.category == BoonCategory::Cursed && b.downside.is_none() {
                self.err(id, f("downside"), "a cursed boon needs a downside");
            }
            if !b.stackable && b.max_stacks != 1 {
                self.err(id, f("max_stacks"), "must be 1 when `stackable` is false");
            }
            if b.weight == 0 {
                self.err(id, f("weight"), "must be > 0");
            }
        }
    }

    /// [CONTENT-022] A display-only client texture path: non-empty, a `.blp` file. Whether the
    /// client has it is `asset-manifest derive`'s check, since the validator has no client.
    fn client_texture(&mut self, id: &str, field: &str, path: &str) {
        if path.is_empty() || !path.to_ascii_lowercase().ends_with(".blp") {
            self.err(
                id,
                f(field),
                format!("`{path}` is not a client texture path ending in `.blp`"),
            );
        }
    }

    /// [CONTENT-022] A dungeon's Guild Hall view: a building path ending in `.wmo`, a field of
    /// view of 20..=90 degrees, and a camera on the map (within 32 tiles of its centre) whose eye
    /// is at least a yard from the point it looks at.
    fn hall_view(&mut self, id: &str, view: &crate::run::HallView) {
        if view.wmo.is_empty() || !view.wmo.to_ascii_lowercase().ends_with(".wmo") {
            self.err(
                id,
                f("hall_view.wmo"),
                format!(
                    "`{}` is not a client building path ending in `.wmo`",
                    view.wmo
                ),
            );
        }
        let camera = &view.camera;
        if !(20..=90).contains(&camera.fov_deg) {
            self.err(
                id,
                f("hall_view.camera.fov_deg"),
                format!("{} is outside 20..=90 degrees", camera.fov_deg),
            );
        }
        // 32 tiles of 1600/3 yards from the map's centre, in milli-yards.
        const MAP_EDGE_MILLI: i64 = 32 * 1_600_000 / 3;
        for (field, point) in [
            ("hall_view.camera.pos_milli", camera.pos_milli),
            ("hall_view.camera.look_at_milli", camera.look_at_milli),
        ] {
            if point.iter().any(|c| i64::from(*c).abs() > MAP_EDGE_MILLI) {
                self.err(id, f(field), format!("{point:?} is off the map"));
            }
        }
        let apart: i64 = (0..3)
            .map(|i| {
                let d = i64::from(camera.pos_milli[i]) - i64::from(camera.look_at_milli[i]);
                d * d
            })
            .sum();
        if apart < 1_000 * 1_000 {
            self.err(
                id,
                f("hall_view.camera"),
                "`pos_milli` and `look_at_milli` are less than a yard apart",
            );
        }
    }

    fn modifiers(&mut self) {
        let t = self.t;
        for (k, m) in t.modifiers.iter() {
            let id = t.modifiers.id_of(k);
            if m.on_party.is_none() && m.on_enemies.is_none() {
                self.err(id, None, "needs `on_party` or `on_enemies`");
            }
            if m.enemies != ModifierEnemies::All && m.on_enemies.is_none() {
                self.err(id, f("enemies"), "filters `on_enemies`, which is not set");
            }
            if m.reward_mult_bp < 10_000 {
                self.err(id, f("reward_mult_bp"), "must be >= 10000");
            }
        }
    }

    fn dungeons(&mut self) {
        let t = self.t;
        for (k, dg) in t.dungeons.iter() {
            let id = t.dungeons.id_of(k);
            if dg.segments.is_empty() {
                self.err(id, f("segments"), "needs at least one segment");
            }
            if let Some(art) = &dg.art {
                self.client_texture(id, "art", art);
            }
            if let Some(view) = &dg.hall_view {
                self.hall_view(id, view);
            }
            // Hero generation clamps levels into this range (spec 07 §3.4
            // step 4); an inverted range has no level in it.
            if dg.level_range[0] > dg.level_range[1] {
                self.err(id, f("level_range"), "the low end exceeds the high end");
            }
            let exits: Vec<usize> = dg
                .segments
                .iter()
                .enumerate()
                .filter(|(_, s)| matches!(s.node, Some(Node::Exit)))
                .map(|(i, _)| i)
                .collect();
            if exits.len() != 1 || exits.first() != Some(&(dg.segments.len().saturating_sub(1))) {
                self.err(
                    id,
                    f("segments"),
                    "exactly one segment ends in `exit`, and it is the last",
                );
            }
            let zones: BTreeSet<&str> = dg.zones.iter().map(String::as_str).collect();
            let mut seg_ids = BTreeSet::new();
            let mut boss_nodes = BTreeSet::new();
            for (i, seg) in dg.segments.iter().enumerate() {
                let path = idx("", "segments", i);
                if !seg_ids.insert(seg.id.as_str()) {
                    self.err(
                        id,
                        f(at(&path, "id")),
                        format!("segment id `{}` is used twice", seg.id),
                    );
                }
                // ADR-0018: a 0-length segment adds no walk progress, so an
                // `encounters: false` one would not reset `steps_since_fight`.
                if seg.length_ticks == 0 {
                    self.err(
                        id,
                        f(at(&path, "length_ticks")),
                        "must be >= 1 (spec 06 §5.1)",
                    );
                }
                if !zones.contains(seg.zone.as_str()) {
                    self.err(
                        id,
                        f(at(&path, "zone")),
                        format!("zone `{}` is not declared in `zones`", seg.zone),
                    );
                }
                match &seg.node {
                    Some(Node::Boss(boss)) => {
                        boss_nodes.insert(i);
                        if seg.encounters {
                            self.err(id, f(at(&path, "encounters")), "a boss segment is an approach: set `encounters: false` (spec 06 §5.1)");
                        }
                        let packs: Vec<&crate::id::PackId> = match boss {
                            BossNode::Single(p) => vec![p],
                            BossNode::Sequence(ps) => {
                                if !SEQUENCE_PACKS.contains(&ps.len()) {
                                    self.err(
                                        id,
                                        f(at(&path, "node.boss")),
                                        "a boss sequence has 2-3 packs (spec 13 §7.3)",
                                    );
                                }
                                ps.iter().collect()
                            }
                        };
                        for p in packs {
                            let Some(pack) = t.by_id(p) else { continue };
                            let has_boss = pack.units.iter().any(|u| {
                                t.by_id(&u.creature)
                                    .is_some_and(|c| c.classification == Classification::Boss)
                            });
                            if !has_boss {
                                self.err(id, f(at(&path, "node.boss")), format!(
                                    "boss pack `{p}` has no boss-classified creature (spec 13 §7.3)"
                                ));
                            }
                        }
                    }
                    Some(Node::Event(None)) if dg.event_table.is_empty() => {
                        self.err(
                            id,
                            f(at(&path, "node.event")),
                            "`event: null` draws from `event_table`, which is empty",
                        );
                    }
                    _ => {}
                }
            }
            for (i, e) in dg.pack_table.iter().enumerate() {
                let path = idx("", "pack_table", i);
                if e.weight == 0 {
                    self.err(id, f(at(&path, "weight")), "must be > 0");
                }
                // ADR-0018: `pack_table` is the random-encounter table, so
                // it holds no boss.
                if let Some(pack) = t.by_id(&e.pack)
                    && let Some(u) = pack.units.iter().find(|u| {
                        t.by_id(&u.creature)
                            .is_some_and(|c| c.classification == Classification::Boss)
                    })
                {
                    self.err(id, f(at(&path, "pack")), format!(
                        "pack `{}` has boss-classified `{}`; `pack_table` is the random-encounter table (spec 06 §5.1)",
                        e.pack, u.creature
                    ));
                }
                for z in &e.zones {
                    if !zones.contains(z.as_str()) {
                        self.err(
                            id,
                            f(at(&path, "zones")),
                            format!("zone `{z}` is not declared in `zones`"),
                        );
                    }
                }
            }
            for (i, e) in dg.event_table.iter().enumerate() {
                if e.weight == 0 {
                    self.err(
                        id,
                        f(at(&idx("", "event_table", i), "weight")),
                        "must be > 0",
                    );
                }
            }
            // [RUN-027]: the entrance events run before the walk, with run
            // gold 0 and no fight of the run yet.
            for (i, e) in dg.prelude_events.iter().enumerate() {
                let path = idx("", "prelude_events", i);
                if e.weight == 0 {
                    self.err(id, f(at(&path, "weight")), "must be > 0");
                }
                let Some(ev) = t.by_id(&e.event) else {
                    continue;
                };
                for o in &ev.options {
                    if matches!(o.cost, Some(EventCost::GoldCopper(_))) {
                        self.err(id, f(at(&path, "event")), format!(
                            "option `{}` of `{}` costs gold; run gold is 0 at the entrance (spec 06 §5.1, [RUN-027])",
                            o.label, e.event
                        ));
                    }
                    if o.outcomes
                        .iter()
                        .flat_map(|w| &w.actions)
                        .any(|a| matches!(a, Outcome::Fight { .. }))
                    {
                        self.err(id, f(at(&path, "event")), format!(
                            "option `{}` of `{}` has a `fight` outcome; an entrance event starts no fight (spec 06 §5.1, [RUN-027])",
                            o.label, e.event
                        ));
                    }
                }
            }
            for seg in dg.segments.iter().filter(|s| s.encounters) {
                if !dg.pack_table.iter().any(|e| e.zones.contains(&seg.zone)) {
                    self.err(
                        id,
                        f("pack_table"),
                        format!("zone `{}` has encounter segments but no pack", seg.zone),
                    );
                }
            }
            if let Some(n) = dg.clear_at_node
                && !boss_nodes.contains(&usize::from(n))
            {
                self.err(
                    id,
                    f("clear_at_node"),
                    format!("segment {n} has no boss node (spec 13 §7.3)"),
                );
            }
            if let Some(floor) = &dg.boss_loot_floor
                && let Some(problem) = boss_loot_floor_problem(t, floor)
            {
                self.err(
                    id,
                    f("boss_loot_floor"),
                    format!("`{floor}` {problem} (spec 08 §4.6, `[PROG-062]`)"),
                );
            }
        }
        self.dungeon_unlocks();
    }

    /// Spec 08 §4.6: `unlock_requires` form a DAG with at least one root.
    fn dungeon_unlocks(&mut self) {
        let t = self.t;
        if t.dungeons.is_empty() {
            return;
        }
        if !t.dungeons.iter().any(|(_, d)| d.unlock_requires.is_empty()) {
            let file = self.kind_file(t.dungeons.ids(), "dungeons/");
            self.err_file(
                &file,
                "no dungeon has an empty `unlock_requires`; nothing is unlocked at the start",
            );
        }
        let mut state: BTreeMap<&str, u8> = BTreeMap::new(); // 1 = visiting, 2 = done
        for start in t.dungeons.ids() {
            if let Some(cycle) = find_cycle(start, &mut state, &|id| {
                t.dungeons
                    .key_str(id)
                    .map(|k| {
                        t.get(k)
                            .unlock_requires
                            .iter()
                            .map(|d| d.as_str())
                            .collect()
                    })
                    .unwrap_or_default()
            }) {
                self.err(
                    &cycle,
                    f("unlock_requires"),
                    "unlock requirements form a cycle",
                );
            }
        }
    }

    fn packs(&mut self) {
        let t = self.t;
        let summoners = summon_abilities(t);
        for (k, pack) in t.packs.iter() {
            let id = t.packs.id_of(k);
            if !PACK_UNITS.contains(&pack.units.len()) {
                self.err(
                    id,
                    f("units"),
                    format!("{} units; a pack has 1-6", pack.units.len()),
                );
            }
            let allows_summons = pack.features.contains(&crate::run::PackFeature::Summons);
            for (i, u) in pack.units.iter().enumerate() {
                let path = idx("", "units", i);
                let Some(c) = t.by_id(&u.creature) else {
                    continue;
                };
                if !allows_summons
                    && let Some(a) = c
                        .abilities
                        .iter()
                        .chain(std::iter::once(&c.basic_attack))
                        .find(|a| summoners.contains(a.as_str()))
                {
                    self.err(id, f(at(&path, "creature")), format!(
                        "`{}` can use `{a}`, which summons; the pack must declare `features: [\"summons\"]` (spec 05 §7.1)",
                        u.creature
                    ));
                }
                if u.inactive_at_start {
                    // An inactive unit gets no ATB fill (spec 05 §3), so
                    // only a unit that starts active can cast the wake-up.
                    let active = pack.units.iter().filter(|o| !o.inactive_at_start);
                    let mut reach = active.filter_map(|o| t.by_id(&o.creature)).any(|o| {
                        o.abilities
                            .iter()
                            .chain(std::iter::once(&o.basic_attack))
                            .any(|a| {
                                ability_reaches(t, a.as_str(), is_activate, &mut BTreeSet::new())
                            })
                    });
                    reach |= pack
                        .opening_auras
                        .iter()
                        .any(|a| aura_reaches(t, a.as_str(), is_activate, &mut BTreeSet::new()));
                    if !reach {
                        self.err(id, f(at(&path, "inactive_at_start")), "no unit that starts active, and no opening aura, has an `activate` effect to wake this unit (spec 13 §7.3)");
                    }
                }
            }
            // ADR-0028: combat setup applies an opening aura like any
            // in-combat `ApplyAura` (spec 04 §3.11), so it is never `Permanent`.
            for (i, a) in pack.opening_auras.iter().enumerate() {
                if let Some(key) = t.auras.key_str(a.as_str())
                    && t.auras.get(key).scope == AuraScope::Permanent
                {
                    self.err(id, f(idx("", "opening_auras", i)), format!(
                        "`{a}` has scope `permanent`; a permanent aura is granted at unit build, never applied in combat (ADR-0028, [ABIL-023])"
                    ));
                }
            }
            if !allows_summons {
                for (i, a) in pack.opening_auras.iter().enumerate() {
                    if aura_reaches(t, a.as_str(), is_summon, &mut BTreeSet::new()) {
                        self.err(id, f(idx("", "opening_auras", i)), format!(
                            "`{a}` summons; the pack must declare `features: [\"summons\"]` (spec 05 §7.1)"
                        ));
                    }
                }
            }
        }
        // A hero kit never summons in v1.
        for (sk, spec) in t.specs.iter() {
            for (i, a) in spec.kit.iter().enumerate() {
                if summoners.contains(a.as_str()) {
                    let sid = t.specs.id_of(sk);
                    self.err(
                        sid,
                        f(idx("", "kit", i)),
                        format!("`{a}` summons; hero summons are not in v1 (spec 05 §7.1)"),
                    );
                }
            }
        }
    }

    fn events(&mut self) {
        let t = self.t;
        for (k, ev) in t.events.iter() {
            let id = t.events.id_of(k);
            if !EVENT_OPTIONS.contains(&ev.options.len()) {
                self.err(
                    id,
                    f("options"),
                    format!("{} options; an event has 2-3", ev.options.len()),
                );
            }
            // ADR-0020: an option the run's coin cannot pay is greyed, so the
            // always-resolvable option must be free as well as unconditional.
            let free = |o: &EventOption| {
                o.requirement.is_none()
                    && !matches!(o.cost, Some(EventCost::GoldCopper(c)) if c > 0)
            };
            if !ev.options.iter().any(free) {
                self.err(
                    id,
                    f("options"),
                    "at least one option must have no requirement and no gold cost, so the choice always resolves (spec 06 §5.1)",
                );
            }
            for (i, opt) in ev.options.iter().enumerate() {
                let path = idx("", "options", i);
                if opt.outcomes.is_empty() {
                    self.err(
                        id,
                        f(at(&path, "outcomes")),
                        "an option needs at least one outcome",
                    );
                }
                for (j, w) in opt.outcomes.iter().enumerate() {
                    let out = idx(&path, "outcomes", j);
                    if w.weight == 0 {
                        self.err(id, f(at(&out, "weight")), "must be > 0");
                    }
                    // ADR-0027: a purchase applies the item's `on_use_aura`
                    // at once, so vendor stock is consumables only; and
                    // `stock_group_clash`.
                    for (a, act) in w.actions.iter().enumerate() {
                        let Outcome::Vendor { stock, .. } = act else {
                            continue;
                        };
                        for (n, item) in stock.iter().enumerate() {
                            if let Some((other, group)) =
                                crate::run::stock_group_clash(t, &stock[..n], item)
                            {
                                self.err(
                                    id,
                                    f(format!("{}.vendor.stock[{n}]", idx(&out, "do", a))),
                                    format!(
                                        "`{item}` and `{other}` have auras of `unique_group` `{group}`; each purchase would take the other off, so neither ever greys (ADR-0036)"
                                    ),
                                );
                            }
                            if t.by_id(item).is_some_and(|d| d.on_use_aura.is_none()) {
                                self.err(
                                    id,
                                    f(format!("{}.vendor.stock[{n}]", idx(&out, "do", a))),
                                    format!(
                                        "`{item}` has no `on_use_aura`; a vendor sells consumables only (ADR-0027)"
                                    ),
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // --- spec 04 §4.1 (creatures) ----------------------------------------

    fn creatures(&mut self) {
        let t = self.t;
        for (k, c) in t.creatures.iter() {
            let id = t.creatures.id_of(k);
            if c.level[0] > c.level[1] {
                self.err(id, f("level"), "min level is above max level");
            }
            self.basic_attack(id, "basic_attack", &c.basic_attack);
            let mut kit: BTreeSet<&str> = c.abilities.iter().map(AbilityId::as_str).collect();
            kit.insert(c.basic_attack.as_str());
            self.gambits_in_kit(id, "gambits", c.gambits.as_str(), &kit);
            // An exported creature with no table is what the data says (spec 08 §3.7:
            // the Remote-Controlled Golem has no rows and no coin).
            let exported = c.source.as_ref().is_some_and(|s| s.vmangos_entry.is_some());
            if c.loot.is_none() && !exported {
                self.warn(id, f("loot"), "creature has no loot table");
            }
        }
    }

    // --- spec 08 §4.6 ----------------------------------------------------

    fn talents(&mut self) {
        let t = self.t;
        let tiers: Option<BTreeSet<u8>> = self
            .tuning
            .progression
            .as_ref()
            .map(|p| p.talent_tiers.iter().copied().collect());
        let mut per: BTreeMap<(&str, u8), Vec<&str>> = BTreeMap::new();
        for (k, tal) in t.talents.iter() {
            let id = t.talents.id_of(k);
            if let Some(tiers) = &tiers
                && !tiers.contains(&tal.tier)
            {
                self.err(
                    id,
                    f("tier"),
                    format!(
                        "tier {} is not in tuning:progression talent_tiers",
                        tal.tier
                    ),
                );
            }
            per.entry((tal.spec.as_str(), tal.tier))
                .or_default()
                .push(id);
        }
        // A tier a spec has no talents at would offer an empty pick.
        if let Some(tiers) = &tiers {
            for (sk, _) in t.specs.iter() {
                let spec = t.specs.id_of(sk);
                for &tier in tiers {
                    if !per.contains_key(&(spec, tier)) {
                        self.err(
                            spec,
                            f("talents"),
                            format!("{spec} has 0 talent(s) at tier {tier}; each tier offers 2-3"),
                        );
                    }
                }
            }
        }
        for ((spec, tier), ids) in per {
            if !TALENTS_PER_TIER.contains(&ids.len()) {
                self.err(
                    ids[0],
                    f("tier"),
                    format!(
                        "{spec} has {} talent(s) at tier {tier}; each tier offers 2-3",
                        ids.len()
                    ),
                );
            }
        }
    }

    fn loot(&mut self) {
        let t = self.t;
        for (k, table) in t.loot.iter() {
            let id = t.loot.id_of(k);
            for (i, e) in table.entries.iter().enumerate() {
                let path = idx("", "entries", i);
                if e.item.is_some() == e.reference.is_some() {
                    self.err(id, f(path.clone()), "exactly one of `item` and `reference`");
                }
                if e.chance_bp > 10_000 {
                    self.err(id, f(at(&path, "chance_bp")), "must be <= 10000");
                }
                if e.group == 0 && e.chance_bp == 0 {
                    self.err(id, f(at(&path, "chance_bp")), "a group-0 entry rolls on its own chance and would never drop; use chance_bp > 0 or a group");
                } else if e.reference.is_some() && e.chance_bp == 0 {
                    // ADR-0019: a grouped reference is not a group member.
                    self.err(id, f(at(&path, "chance_bp")), "a reference rolls on its own chance, in any group, and would never drop; use chance_bp > 0");
                }
                if e.count[0] < 1 || e.count[0] > e.count[1] {
                    self.err(id, f(at(&path, "count")), "needs 1 <= min <= max");
                } else if e.reference.is_some() && e.count[1] > MAX_REF_COUNT {
                    // ADR-0019: a reference is processed `count` max times
                    // (vmangos `maxcount` is a u8).
                    self.err(id, f(at(&path, "count")), format!("a reference is processed `count` max times; max must be <= {MAX_REF_COUNT}"));
                }
                // ADR-0019: a grouped reference processes only that group
                // of its table, so the group must have item entries.
                if let Some(r) = &e.reference
                    && e.group > 0
                    && let Some(rk) = t.loot.key_str(r.as_str())
                    && !t
                        .get(rk)
                        .entries
                        .iter()
                        .any(|x| x.group == e.group && x.item.is_some())
                {
                    self.err(id, f(at(&path, "group")), format!("{r} has no group {} item entries; a grouped reference processes only that group and would never drop", e.group));
                }
            }
            // ADR-0019: one roll walks a group's explicit chances, so past
            // 10000 its later entries could never drop.
            let mut sums: BTreeMap<u8, u32> = BTreeMap::new();
            for e in table
                .entries
                .iter()
                .filter(|e| e.group > 0 && e.item.is_some())
            {
                let sum = sums.entry(e.group).or_default();
                *sum = sum.saturating_add(e.chance_bp);
            }
            for (group, sum) in sums {
                if sum > 10_000 {
                    self.err(
                        id,
                        f("entries"),
                        format!("group {group}'s explicit chance_bp sum to {sum}; a group's must be <= 10000"),
                    );
                }
            }
            if let Some(c) = table.coin_copper
                && c[0] > c[1]
            {
                self.err(id, f("coin_copper"), "min is above max");
            }
        }
        // No reference cycles; depth <= max_ref_depth. A grouped reference
        // processes only its group's item entries, never the target's own
        // references (ADR-0019), so it is not an edge: it adds one level of
        // nesting and stops there.
        let refs_of = |id: &str| -> Vec<&str> {
            t.loot
                .key_str(id)
                .map(|k| {
                    t.get(k)
                        .entries
                        .iter()
                        .filter(|e| e.group == 0)
                        .filter_map(|e| e.reference.as_ref())
                        .map(|r| r.as_str())
                        .collect()
                })
                .unwrap_or_default()
        };
        let grouped_refs = |id: &str| -> bool {
            t.loot.key_str(id).is_some_and(|k| {
                t.get(k)
                    .entries
                    .iter()
                    .any(|e| e.group > 0 && e.reference.is_some())
            })
        };
        let mut state = BTreeMap::new();
        let mut cyclic = BTreeSet::new();
        for start in t.loot.ids() {
            if let Some(cycle) = find_cycle(start, &mut state, &refs_of) {
                self.err(&cycle, f("entries"), "loot references form a cycle");
                cyclic.insert(cycle);
            }
        }
        if let Some(max) = self.tuning.loot.as_ref().map(|l| l.max_ref_depth) {
            let mut memo = BTreeMap::new();
            for id in t.loot.ids() {
                let depth = ref_depth(id, &refs_of, &grouped_refs, &mut memo, &mut BTreeSet::new());
                if depth > usize::from(max) {
                    self.err(
                        id,
                        f("entries"),
                        format!("references nest {depth} deep; tuning:loot max_ref_depth is {max}"),
                    );
                }
            }
        }
    }

    fn items(&mut self) {
        let t = self.t;
        // `[PROG-072]`: a book drop needs exactly one book item to drop.
        if let Some(l) = &self.tuning.loot
            && l.book_drop_bp > 0
        {
            let books = t
                .items
                .iter()
                .filter(|(_, i)| i.ability_book.is_some())
                .count();
            if books != 1 {
                self.err("tuning:loot", f("book_drop_bp"), format!(
                    "book_drop_bp is {} but the pack has {books} items with ability_book; needs exactly 1 [PROG-072]",
                    l.book_drop_bp
                ));
            }
            if l.book_drop_bp > 10_000 {
                self.err("tuning:loot", f("book_drop_bp"), "must be <= 10000");
            }
        }
        // `[PROG-074]`: ranks that are on need a cost that never shrinks.
        if let Some(r) = self.tuning.loot.as_ref().map(|l| &l.item_rank)
            && r.first_rank_copies > 0
            && r.copies_growth_bp < 10_000
        {
            self.err(
                "tuning:loot",
                f("item_rank"),
                format!(
                    "copies_growth_bp is {}; must be >= 10000 when ranks are on [PROG-074]",
                    r.copies_growth_bp
                ),
            );
        }
        let bands = self
            .tuning
            .loot
            .as_ref()
            .map(|l| l.random_gear_bands.clone());
        for (k, item) in t.items.iter() {
            let id = t.items.id_of(k);
            if item.armor_type == ArmorType::Shield && item.slot_kind != SlotKind::OffHand {
                self.err(id, f("armor_type"), "a shield goes in `off_hand`");
            }
            let weapon_slot = matches!(
                item.slot_kind,
                SlotKind::OneHand | SlotKind::MainHandOnly | SlotKind::TwoHand | SlotKind::Ranged
            );
            match (weapon_slot, &item.weapon_type, item.slot_kind) {
                (true, None, _) => {
                    self.err(id, f("weapon_type"), "a weapon slot needs a weapon_type")
                }
                (false, Some(_), kind) if kind != SlotKind::OffHand => {
                    self.err(
                        id,
                        f("weapon_type"),
                        "only weapon slots (and off_hand) take a weapon_type",
                    );
                }
                _ => {}
            }
            if item.max_stack < 1 {
                self.err(id, f("max_stack"), "must be >= 1");
            } else if item.max_stack != 1 && item.is_equipment() {
                self.err(
                    id,
                    f("max_stack"),
                    "equipment does not stack; only usable items and books may have max_stack > 1",
                );
            }
            if let Some(steps) = item.ability_book {
                // Spec 08 §4.6, `[PROG-072]` (issue #68): a book is never worn or used.
                if steps < 1 {
                    self.err(id, f("ability_book"), "must be >= 1 [PROG-072]");
                }
                if item.on_equip_aura.is_some() || item.on_use_aura.is_some() {
                    self.err(
                        id,
                        f("ability_book"),
                        "a book has no on_equip_aura or on_use_aura [PROG-072]",
                    );
                }
                if item.armor_type != ArmorType::None || item.weapon_type.is_some() {
                    self.err(
                        id,
                        f("ability_book"),
                        "a book is not worn: armor_type `none`, no weapon_type [PROG-072]",
                    );
                }
            }
            if item.sell_price_copper != 0
                && item.buy_price_copper != 0
                && item.sell_price_copper > item.buy_price_copper
            {
                self.err(id, f("sell_price_copper"), "sells for more than it costs");
            }
            if let Some(bands) = &bands
                && item.tags.iter().any(|tag| tag == RANDOM_GEAR_TAG)
                && !bands
                    .iter()
                    .any(|b| (b[0]..=b[1]).contains(&item.required_level))
            {
                self.err(id, f("required_level"), format!(
                    "random_gear item at level {} falls in no tuning:loot random_gear_bands band",
                    item.required_level
                ));
            }
        }
    }

    // --- spec 03 §6 ([SIM-041]) ------------------------------------------

    // --- spec 07 §5.1 missions (`[CONTENT-035]`, issue #61) -------------

    fn missions(&mut self) {
        let t = self.t;
        for (k, m) in t.missions.iter() {
            let id = t.missions.id_of(k);
            if m.min_heroes == 0 || m.min_heroes > m.max_heroes || m.max_heroes > MISSION_HEROES_MAX
            {
                self.err(
                    id,
                    f("max_heroes"),
                    format!("must have 1 <= min_heroes <= max_heroes <= {MISSION_HEROES_MAX}"),
                );
            }
            if !MISSION_DURATION_TICKS.contains(&m.duration_ticks) {
                self.err(
                    id,
                    f("duration_ticks"),
                    format!(
                        "must be in {}..={}",
                        MISSION_DURATION_TICKS.start(),
                        MISSION_DURATION_TICKS.end()
                    ),
                );
            }
            if u64::from(m.fail_bp) + u64::from(m.crit_bp) > 10_000 {
                self.err(id, f("crit_bp"), "fail_bp + crit_bp must be <= 10000");
            }
            if m.board_weight == 0 {
                self.err(id, f("board_weight"), "must be > 0");
            }
            let r = &m.rewards;
            if let Some([lo, hi]) = r.copper_per_level
                && lo > hi
            {
                self.err(id, f("rewards.copper_per_level"), "must have lo <= hi");
            }
            if let Some(gear) = &r.gear {
                if gear.count == 0 {
                    self.err(id, f("rewards.gear.count"), "must be >= 1");
                }
                let fits = t.items.iter().any(|(_, item)| {
                    item.tags.iter().any(|tag| tag == RANDOM_GEAR_TAG)
                        && gear.armor_types.contains(&item.armor_type)
                });
                if !fits {
                    self.err(
                        id,
                        f("rewards.gear.armor_types"),
                        format!("no `{RANDOM_GEAR_TAG}` item has one of these armor types"),
                    );
                }
            }
            if r.is_empty() {
                self.err(
                    id,
                    f("rewards"),
                    "must give XP, gold, loot, gear or a recruit",
                );
            }
        }
        if let Some(g) = &self.tuning.guild {
            // [GUILD-049] the always-offered defs must fit on one board.
            let size = usize::from(g.missions.board_size);
            if let Some((k, _)) = t.missions.iter().filter(|(_, m)| m.board_always).nth(size) {
                let id = t.missions.id_of(k);
                self.err(
                    id,
                    f("board_always"),
                    format!(
                        "more than tuning:guild missions.board_size ({size}) missions have board_always"
                    ),
                );
            }
            let start = g.starting_level;
            if !t.missions.iter().any(|(_, m)| m.min_level <= start) {
                let file = self.kind_file(t.missions.ids(), "missions.json");
                self.err_file(
                    &file,
                    format!(
                        "no mission has min_level <= tuning:guild starting_level ({start}), so a new guild's board is empty (spec 07 §5.1)"
                    ),
                );
            }
        }
    }

    fn policies(&mut self) {
        let t = self.t;
        let mut by_choice: BTreeMap<ChoiceKind, &str> = BTreeMap::new();
        for (k, p) in t.policies.iter() {
            let id = t.policies.id_of(k);
            if let Some(other) = by_choice.insert(p.choice, id) {
                self.err(
                    id,
                    f("choice"),
                    format!("{other} already covers this choice kind"),
                );
            }
            // Shared with the sim's `SetPolicy` ([SIM-003]).
            for problem in crate::policy::check_rules(p.choice, &p.rules) {
                self.err(id, f(problem.path()), problem.to_string());
            }
        }
        let file = self.kind_file(t.policies.ids(), "policy_defaults.json");
        for ck in ALL_CHOICE_KINDS {
            if !by_choice.contains_key(&ck) {
                self.err_file(
                    &file,
                    format!("no default policy for choice kind {ck:?} [SIM-041]"),
                );
            }
        }
    }

    // --- tuning: specs 04 §4.1, 06 §5.1, 07 §5.1, 08 §4.6, 11 §4.1 ------

    fn tuning_tables(&mut self) {
        let tu = self.tuning;
        if let Some(c) = &tu.combat {
            let id = "tuning:combat";
            let m = &c.crit_mult_bp;
            if [m.melee, m.ranged, m.spell, m.heal]
                .iter()
                .any(|&x| x < BP_ONE)
            {
                self.err(
                    id,
                    f("crit_mult_bp"),
                    "every crit multiplier must be >= 10000",
                );
            }
            if c.armor_k_base == 0 {
                self.err(id, f("armor_k_base"), "must be > 0");
            }
            if c.atb_base_fill == 0 {
                self.err(id, f("atb_base_fill"), "must be > 0");
            }
            if c.atb_speed_min_bp < 1 {
                self.err(id, f("atb_speed_min_bp"), "must be >= 1");
            }
            if c.atb_speed_min_bp > c.atb_speed_max_bp {
                self.err(id, f("atb_speed_max_bp"), "must be >= atb_speed_min_bp");
            }
            if c.combat_max_ticks == 0 {
                self.err(id, f("combat_max_ticks"), "must be > 0");
            }
            // [RUN-025] the preparation fight's backstop.
            if c.prepare_max_ticks == 0 {
                self.err(id, f("prepare_max_ticks"), "must be > 0");
            }
            // [COMBAT-082] The cap sits below INV-TERMINATE's bound. The room that
            // leaves the rest of the run is a tuning judgment (spec 04 change log).
            if let Some(r) = &tu.run
                && c.combat_max_ticks >= r.max_run_ticks
            {
                self.err(
                    id,
                    f("combat_max_ticks"),
                    format!(
                        "{} must be below tuning:run max_run_ticks ({})",
                        c.combat_max_ticks, r.max_run_ticks
                    ),
                );
            }
        }
        if let Some(p) = &tu.progression {
            let id = "tuning:progression";
            if p.xp_to_next.len() < usize::from(p.level_cap) {
                self.err(
                    id,
                    f("xp_to_next"),
                    format!(
                        "{} entries; needs at least level_cap ({})",
                        p.xp_to_next.len(),
                        p.level_cap
                    ),
                );
            }
            if p.xp_to_next.windows(2).any(|w| w[0] >= w[1]) {
                self.err(id, f("xp_to_next"), "must be strictly increasing");
            }
            if p.talent_tiers.iter().any(|&l| l > TALENT_TIER_LEVEL_MAX) {
                self.err(
                    id,
                    f("talent_tiers"),
                    format!("every tier level must be <= {TALENT_TIER_LEVEL_MAX}"),
                );
            }
        }
        if let Some(g) = &tu.guild {
            let id = "tuning:guild";
            if g.guild_xp_curve.len() < 2
                || g.guild_xp_curve[0] != 0
                || g.guild_xp_curve.windows(2).any(|w| w[0] >= w[1])
            {
                self.err(
                    id,
                    f("guild_xp_curve"),
                    "must start at 0, have >= 2 entries, and strictly increase",
                );
            }
            // Widened: content weights are u32 and must not overflow.
            let r = &g.rarity_weights_bp;
            if [r.common, r.uncommon, r.rare, r.epic]
                .iter()
                .map(|&x| u64::from(x))
                .sum::<u64>()
                != 10_000
            {
                self.err(id, f("rarity_weights_bp"), "must sum to 10000");
            }
            if g.roster_cap_base < ROSTER_CAP_BASE_MIN {
                self.err(
                    id,
                    f("roster_cap_base"),
                    format!("must be >= {ROSTER_CAP_BASE_MIN}"),
                );
            }
            for (field, r) in [
                ("name_rules", &g.name_rules),
                ("guild_name_rules", &g.guild_name_rules),
            ] {
                if r.min == 0 || r.min > r.max {
                    self.err(id, f(field), "must have 1 <= min <= max");
                }
            }
            // [GUILD-002] ADR-0023: every default "<Name>'s Company" of a
            // valid hero name must itself pass `RenameGuild`.
            let (hero, guild) = (&g.name_rules, &g.guild_name_rules);
            let n = u16::try_from(DEFAULT_GUILD_NAME_SUFFIX.chars().count()).unwrap_or(u16::MAX);
            let rules_ok = |r: &crate::tuning::NameRules| r.min >= 1 && r.min <= r.max;
            if rules_ok(hero)
                && rules_ok(guild)
                && (u16::from(guild.min) > u16::from(hero.min).saturating_add(n)
                    || u16::from(hero.max).saturating_add(n) > u16::from(guild.max))
            {
                self.err(
                    id,
                    f("guild_name_rules"),
                    format!(
                        "must admit every default \"<Name>{DEFAULT_GUILD_NAME_SUFFIX}\" (min <= name_rules.min + {n}, name_rules.max + {n} <= max)"
                    ),
                );
            }
            if g.starter_trait_slate == 0 {
                self.err(id, f("starter_trait_slate"), "must be >= 1");
            }
            // [CONTENT-035] the mission board (spec 07 §3.10, §5.1).
            let m = &g.missions;
            if m.board_size == 0 {
                self.err(id, f("missions.board_size"), "must be >= 1");
            }
            if m.board_refresh_ticks < BOARD_REFRESH_TICKS_MIN {
                self.err(
                    id,
                    f("missions.board_refresh_ticks"),
                    format!("must be >= {BOARD_REFRESH_TICKS_MIN}"),
                );
            }
            for (field, bp) in [
                ("fail_bp_min", m.fail_bp_min),
                ("crit_bp_max", m.crit_bp_max),
            ] {
                if bp > 10_000 {
                    self.err(id, f(format!("missions.{field}")), "must be <= 10000");
                }
            }
            self.rarity_auras(&g.rarity_stat_mult_bp);
        }
        if let Some(r) = &tu.run {
            let id = "tuning:run";
            if r.min_steps_between_fights >= r.max_steps_between_fights {
                self.err(
                    id,
                    f("min_steps_between_fights"),
                    "must be < max_steps_between_fights",
                );
            }
            if r.cap_chance_bp > 10_000 {
                self.err(id, f("cap_chance_bp"), "must be <= 10000");
            }
            if r.offer_count < 2 {
                self.err(id, f("offer_count"), "must be >= 2");
            }
            // ADR-0048 D1: the same two roll rules for each dungeon's pacing, after its
            // `encounter_pacing` is merged over `tuning:run` (spec 06 §5.1).
            let t = self.t;
            for (k, dg) in t.dungeons.iter() {
                if dg.encounter_pacing.is_none() {
                    continue;
                }
                let id = t.dungeons.id_of(k);
                let p = dg.pacing(r);
                if p.min_steps_between_fights >= p.max_steps_between_fights {
                    self.err(
                        id,
                        f("encounter_pacing.min_steps_between_fights"),
                        format!(
                            "{} must be < max_steps_between_fights ({}), merged over tuning:run",
                            p.min_steps_between_fights, p.max_steps_between_fights
                        ),
                    );
                }
                if p.cap_chance_bp > 10_000 {
                    self.err(id, f("encounter_pacing.cap_chance_bp"), "must be <= 10000");
                }
            }
        }
        if let Some(a) = &tu.abilities {
            // Spec 05 §5.3 `[ABIL-066]` (issue #68).
            let id = "tuning:abilities";
            if a.start_count < 1 {
                self.err(id, f("start_count"), "must be >= 1 [ABIL-066]");
            }
            if a.learn_levels.windows(2).any(|w| w[0] >= w[1]) {
                self.err(
                    id,
                    f("learn_levels"),
                    "must be strictly ascending [ABIL-066]",
                );
            }
            if let Some(p) = &tu.progression
                && a.learn_levels.iter().any(|&l| l > p.level_cap)
            {
                self.err(
                    id,
                    f("learn_levels"),
                    format!(
                        "every level must be <= tuning:progression level_cap ({}) [ABIL-066]",
                        p.level_cap
                    ),
                );
            }
            if usize::from(a.start_count) + a.learn_levels.len() != usize::from(a.ability_max) {
                self.err(
                    id,
                    f("ability_max"),
                    format!(
                        "must equal start_count + learn_levels count ({}) [ABIL-066]",
                        usize::from(a.start_count) + a.learn_levels.len()
                    ),
                );
            }
            let w = &a.quality_weights_bp;
            let sum =
                u64::from(w.common) + u64::from(w.uncommon) + u64::from(w.rare) + u64::from(w.epic);
            if sum != 10_000 {
                self.err(
                    id,
                    f("quality_weights_bp"),
                    format!("must sum to 10000; sums to {sum} [ABIL-066]"),
                );
            }
            let p = &a.quality_power_bp;
            let power = [p.common, p.uncommon, p.rare, p.epic];
            if power[0] < 10_000 || power.windows(2).any(|w| w[0] > w[1]) {
                self.err(id, f("quality_power_bp"), "every value must be >= 10000 and non-decreasing from common to epic [ABIL-066]");
            }
        }
        if let Some(gp) = &tu.gear_presets {
            // Spec 12 `[TEST-043]`: `starter` is the set fresh presets use.
            let id = "tuning:gear_presets";
            if !gp.sets.contains_key(GEAR_SET_STARTER) {
                self.err(id, f("sets"), format!("must define `{GEAR_SET_STARTER}`"));
            }
            for (name, set) in &gp.sets {
                for (i, item) in set.items.iter().enumerate() {
                    let field = || f(format!("sets.{name}.items[{i}]"));
                    if set.items[..i].contains(item) {
                        self.err(id, field(), format!("`{item}` is listed twice"));
                    } else if self.t.by_id(item).is_some_and(|d| d.on_use_aura.is_some()) {
                        self.err(
                            id,
                            field(),
                            format!("`{item}` is a consumable, not equipment"),
                        );
                    }
                }
            }
        }
        if let Some(s) = &tu.save {
            let id = "tuning:save";
            if !OFFLINE_CAP_HOURS.contains(&s.offline_cap_hours_default) {
                self.err(id, f("offline_cap_hours_default"), "must be in 1..=168");
            }
            if s.autosave_interval_ticks < AUTOSAVE_TICKS_MIN {
                self.err(
                    id,
                    f("autosave_interval_ticks"),
                    format!("must be >= {AUTOSAVE_TICKS_MIN}"),
                );
            }
        }
    }

    // --- warnings ([CONTENT-013], [CONTENT-023]) -------------------------

    /// Tags not listed in `tuning:tags` `known_tags`.
    fn tags(&mut self) {
        let t = self.t;
        let Some(tags) = &self.tuning.tags else {
            return;
        };
        let known: BTreeSet<&str> = tags.known_tags.iter().map(String::as_str).collect();
        let mut found: Vec<(String, String, String)> = Vec::new();
        let mut one = |id: &str, field: String, tag: &String| {
            if !known.contains(tag.as_str()) {
                found.push((id.to_owned(), field, tag.clone()));
            }
        };
        macro_rules! item_tags {
            ($($field:ident: $marker:ident => $def:ty;)*) => {
                $( for (k, def) in t.$field.iter() {
                    for (i, tag) in def.tags.iter().enumerate() {
                        one(t.$field.id_of(k), idx("", "tags", i), tag);
                    }
                } )*
            };
        }
        crate::db::for_each_table_kind!(item_tags);
        for (k, spec) in t.specs.iter() {
            for (i, tag) in spec.tags.iter().enumerate() {
                one(t.specs.id_of(k), idx("", "tags", i), tag);
            }
        }
        for (k, ev) in t.events.iter() {
            for (i, opt) in ev.options.iter().enumerate() {
                for (j, tag) in opt.tags.iter().enumerate() {
                    one(
                        t.events.id_of(k),
                        idx(&idx("", "options", i), "tags", j),
                        tag,
                    );
                }
            }
        }
        for (k, p) in t.policies.iter() {
            for (i, rule) in p.rules.iter().enumerate() {
                let path = idx("", "rules", i);
                for (field, pred) in [("when", &rule.when), ("unless", &rule.unless)] {
                    if let Some(tag) = pred.as_ref().and_then(|p| p.option_has_tag.as_ref()) {
                        one(
                            t.policies.id_of(k),
                            format!("{path}.{field}.option_has_tag"),
                            tag,
                        );
                    }
                }
                if let Preference::OptionTag(tag) = &rule.prefer {
                    one(
                        t.policies.id_of(k),
                        format!("{path}.prefer.option_tag"),
                        tag,
                    );
                }
            }
        }
        for (id, field, tag) in found {
            self.warn(
                &id,
                f(field),
                format!("tag `{tag}` is not in tuning:tags known_tags [CONTENT-013]"),
            );
        }
    }

    /// Spec 07 §3.4 step 7 (`[GUILD-014]`, `[GUILD-031]`): a rarity's stat
    /// multiplier reaches the hero through the permanent aura
    /// `aura:rarity.<rarity>`, whose every `stat_mult` must equal
    /// `rarity_stat_mult_bp - 10000`; a rarity at 10000 may have none.
    fn rarity_auras(&mut self, mult: &RarityTable<u32>) {
        let t = self.t;
        for rarity in Rarity::ALL {
            let want = i64::from(*mult.get(rarity)) - i64::from(BP_ONE);
            let aura_id = rarity.aura_id();
            let field = f(format!("rarity_stat_mult_bp.{}", rarity.name()));
            let Some(key) = t.auras.key_str(&aura_id) else {
                if want != 0 {
                    self.err(
                        "tuning:guild",
                        field,
                        format!("needs the permanent aura `{aura_id}` (spec 07 §3.4 step 7)"),
                    );
                }
                continue;
            };
            self.referenced.insert(aura_id.clone());
            let def = t.auras.get(key);
            let mults: Vec<i64> = def
                .modifiers
                .iter()
                .filter_map(|m| match m {
                    Modifier::StatMult { bp, .. } => Some(i64::from(*bp)),
                    _ => None,
                })
                .collect();
            let only_mults = mults.len() == def.modifiers.len();
            if def.scope != AuraScope::Permanent
                || !only_mults
                || mults.iter().any(|&bp| bp != want)
                || (want != 0 && mults.is_empty())
            {
                self.err(
                    &aura_id,
                    f("modifiers"),
                    format!(
                        "a rarity aura is permanent and holds only `stat_mult` modifiers of {want} bp (tuning:guild rarity_stat_mult_bp)"
                    ),
                );
            }
        }
    }

    /// Auras nothing refers to ([CONTENT-023]).
    fn unused(&mut self) {
        let t = self.t;
        let unused: Vec<&str> = t
            .auras
            .ids()
            .filter(|id| !self.referenced.contains(*id))
            .collect();
        for id in unused {
            self.warn(id, None, crate::error::AURA_UNUSED);
        }
    }
}

/// `Chance`/`Conditional` nesting depth of one effect (`[ABIL-013]`).
fn effect_depth(e: &Effect) -> usize {
    match e {
        Effect::Chance { then, .. } => 1 + then.iter().map(effect_depth).max().unwrap_or(0),
        Effect::Conditional {
            then, otherwise, ..
        } => {
            1 + then
                .iter()
                .chain(otherwise)
                .map(effect_depth)
                .max()
                .unwrap_or(0)
        }
        _ => 0,
    }
}

/// The units an effect names, not counting those inside `Chance`/`Conditional`.
fn whos(e: &Effect) -> Vec<Who> {
    match e {
        Effect::ApplyAura { on, .. }
        | Effect::RemoveAura { on, .. }
        | Effect::ModifyResource { on, .. }
        | Effect::Flee { on }
        | Effect::Activate { on }
        | Effect::ModifyThreat { on, .. } => vec![*on],
        Effect::TriggerAbility { on, as_caster, .. } => vec![*on, *as_caster],
        Effect::Damage { .. }
        | Effect::Heal { .. }
        | Effect::Taunt
        | Effect::Interrupt
        | Effect::Resurrect { .. }
        | Effect::Summon { .. }
        | Effect::Chance { .. }
        | Effect::Conditional { .. } => Vec::new(),
    }
}

/// Calls `f` on every effect, including those inside `Chance`/`Conditional`.
fn visit_effects<'e>(effects: &'e [Effect], f: &mut dyn FnMut(&'e Effect)) {
    for e in effects {
        f(e);
        match e {
            Effect::Chance { then, .. } => visit_effects(then, f),
            Effect::Conditional {
                then, otherwise, ..
            } => {
                visit_effects(then, f);
                visit_effects(otherwise, f);
            }
            _ => {}
        }
    }
}

/// A direct heal: a single-ally ability with a top-level `Heal`.
fn is_taunt(a: &AbilityDef) -> bool {
    a.effects.iter().any(|e| matches!(e, Effect::Taunt))
}

fn is_direct_heal(a: &AbilityDef) -> bool {
    matches!(a.targeting, Targeting::Single { side: Side::Allies })
        && a.effects.iter().any(|e| matches!(e, Effect::Heal { .. }))
}

/// Spec 05 §7.1: a duration-less combat aura is fine if it ends itself.
fn self_terminating(a: &AuraDef) -> bool {
    a.triggers
        .iter()
        .any(|t| matches!(t.on, TriggerEvent::OnHpBelowBp { .. }))
        || a.modifiers
            .iter()
            .any(|m| matches!(m, Modifier::Absorb { .. }))
}

/// DFS from `start`; returns an id on a cycle the first time one is found.
/// `state`: 1 = on the stack, 2 = finished.
fn find_cycle<'s>(
    start: &'s str,
    state: &mut BTreeMap<&'s str, u8>,
    next: &dyn Fn(&'s str) -> Vec<&'s str>,
) -> Option<String> {
    match state.get(start) {
        Some(1) => return Some(start.to_owned()),
        Some(_) => return None,
        None => {}
    }
    state.insert(start, 1);
    let mut found = None;
    for n in next(start) {
        if let Some(c) = find_cycle(n, state, next) {
            found = Some(c);
            break;
        }
    }
    state.insert(start, 2);
    found
}

/// Reference nesting depth of a loot table (0 = no references): 1 + the
/// depth of each group-0 reference's table, and 1 for a grouped reference
/// (it never follows its table's references). Cycles count as depth 0 past
/// the repeat; they are reported separately.
fn ref_depth<'s>(
    id: &'s str,
    next: &dyn Fn(&'s str) -> Vec<&'s str>,
    grouped: &dyn Fn(&'s str) -> bool,
    memo: &mut BTreeMap<&'s str, usize>,
    stack: &mut BTreeSet<&'s str>,
) -> usize {
    if let Some(&d) = memo.get(id) {
        return d;
    }
    if !stack.insert(id) {
        return 0;
    }
    let leaf = usize::from(grouped(id));
    let d = next(id)
        .into_iter()
        .map(|n| 1 + ref_depth(n, next, grouped, memo, stack))
        .max()
        .unwrap_or(0)
        .max(leaf);
    stack.remove(id);
    memo.insert(id, d);
    d
}

fn is_summon(e: &Effect) -> bool {
    matches!(e, Effect::Summon { .. })
}

fn is_activate(e: &Effect) -> bool {
    matches!(e, Effect::Activate { .. })
}

/// Abilities that summon, directly or through an aura they apply or an
/// ability they trigger.
fn summon_abilities(t: &Tables) -> BTreeSet<&str> {
    t.abilities
        .iter()
        .map(|(k, _)| t.abilities.id_of(k))
        .filter(|id| ability_reaches(t, id, is_summon, &mut BTreeSet::new()))
        .collect()
}

/// Does this ability (or an aura or ability it leads to) have an effect
/// matching `hit`?
fn ability_reaches<'t>(
    t: &'t Tables,
    id: &'t str,
    hit: fn(&Effect) -> bool,
    seen: &mut BTreeSet<&'t str>,
) -> bool {
    if !seen.insert(id) {
        return false;
    }
    let Some(k) = t.abilities.key_str(id) else {
        return false;
    };
    effects_reach(t, &t.get(k).effects, hit, seen)
}

fn aura_reaches<'t>(
    t: &'t Tables,
    id: &'t str,
    hit: fn(&Effect) -> bool,
    seen: &mut BTreeSet<&'t str>,
) -> bool {
    if !seen.insert(id) {
        return false;
    }
    let Some(k) = t.auras.key_str(id) else {
        return false;
    };
    let a = t.get(k);
    a.periodic
        .as_ref()
        .is_some_and(|p| effects_reach(t, &p.effects, hit, seen))
        || a.triggers
            .iter()
            .any(|tr| effects_reach(t, &tr.effects, hit, seen))
}

fn effects_reach<'t>(
    t: &'t Tables,
    effects: &'t [Effect],
    hit: fn(&Effect) -> bool,
    seen: &mut BTreeSet<&'t str>,
) -> bool {
    let mut found = false;
    let mut next_abilities = Vec::new();
    let mut next_auras = Vec::new();
    visit_effects(effects, &mut |e| {
        found |= hit(e);
        match e {
            Effect::TriggerAbility { ability, .. } => next_abilities.push(ability.as_str()),
            Effect::ApplyAura { aura, .. } => next_auras.push(aura.as_str()),
            _ => {}
        }
    });
    found
        || next_abilities
            .into_iter()
            .any(|a| ability_reaches(t, a, hit, seen))
        || next_auras
            .into_iter()
            .any(|a| aura_reaches(t, a, hit, seen))
}

/// How an `Absorb` school reads in a diagnostic: its JSON name, or `any`.
fn school_name(school: Option<School>) -> String {
    match school {
        Some(s) => format!("`{}`", format!("{s:?}").to_lowercase()),
        None => "`any` school".to_owned(),
    }
}

/// Spec 08 §4.6 (`[PROG-062]`): a boss loot floor is item entries only, all in one
/// group N > 0 with `chance_bp == 0`, each Uncommon-or-better equipment, and no
/// coin, so one roll always gives exactly one such item. `None` when it is.
/// An unresolved id is the reference check's error, not this one.
fn boss_loot_floor_problem(t: &Tables, floor: &crate::id::LootId) -> Option<String> {
    let table = t.by_id(floor)?;
    if table.entries.is_empty() {
        return Some("has no entries".to_string());
    }
    if table.coin_copper.is_some() {
        return Some("has `coin_copper`; a floor gives one item and no coin".to_string());
    }
    let group = table.entries[0].group;
    for (i, e) in table.entries.iter().enumerate() {
        let Some(item) = &e.item else {
            return Some(format!(
                "entries[{i}] is a reference; a floor has item entries only"
            ));
        };
        if e.group == 0 {
            return Some(format!(
                "entries[{i}] `{item}` is in group 0; a floor is one group N > 0"
            ));
        }
        if e.group != group {
            return Some(format!(
                "entries[{i}] `{item}` is in group {}, entries[0] in group {group}; a floor is one group",
                e.group
            ));
        }
        if e.chance_bp != 0 {
            return Some(format!(
                "entries[{i}] `{item}` has an explicit chance_bp; a floor's entries are equal-chance (chance_bp 0)"
            ));
        }
        if let Some(def) = t.by_id(item)
            && !def.is_uncommon_plus_equipment()
        {
            return Some(format!(
                "entries[{i}] `{item}` is not Uncommon-or-better equipment"
            ));
        }
    }
    None
}
