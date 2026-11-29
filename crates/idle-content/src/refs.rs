//! Every cross-definition reference, with its field path: spec 09 §5
//! stage 3.
//!
//! Each content type lists its `Id<K>` fields here. Paths follow serde's
//! JSON shape (`effects[0].apply_aura.aura`) so they match parse errors.
//! A new reference field on a `*Def` must be added here, or the validator
//! will not check that it resolves.

use crate::abilities::{AbilityDef, AuraDef, Effect, Modifier, Periodic, Trigger};
use crate::classes::{ClassDef, SpecDef};
use crate::combat::{AbilityRef, Condition, Gambit, GambitListDef, TargetSelector};
use crate::guild::{NamesDef, RaceDef, TraitDef};
use crate::id::{Id, Kind};
use crate::missions::MissionDef;
use crate::policy::PolicyDef;
use crate::progression::{ItemDef, LootTableDef, TalentDef, TalentGrant};
use crate::run::{
    BoonDef, BossNode, CreatureDef, DungeonDef, EventDef, ModifierDef, Node, Outcome, OutcomeScope,
    PackDef, Requirement,
};
use crate::tuning::TuningDef;

/// One reference: the target id, its kind prefix, and where it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ref {
    pub(crate) kind: &'static str,
    pub(crate) id: String,
    pub(crate) field: String,
}

/// Collected references of one definition.
#[derive(Default, Debug)]
pub(crate) struct Refs {
    pub(crate) list: Vec<Ref>,
}

pub(crate) fn at(base: &str, field: &str) -> String {
    if base.is_empty() {
        field.to_owned()
    } else {
        format!("{base}.{field}")
    }
}

pub(crate) fn idx(base: &str, field: &str, i: usize) -> String {
    format!("{}[{i}]", at(base, field))
}

impl Refs {
    fn id<K: Kind>(&mut self, field: String, id: &Id<K>) {
        self.list.push(Ref {
            kind: K::PREFIX,
            id: id.as_str().to_owned(),
            field,
        });
    }

    fn opt<K: Kind>(&mut self, field: String, id: &Option<Id<K>>) {
        if let Some(id) = id {
            self.id(field, id);
        }
    }

    fn ids<K: Kind>(&mut self, base: &str, field: &str, ids: &[Id<K>]) {
        for (i, id) in ids.iter().enumerate() {
            self.id(idx(base, field, i), id);
        }
    }

    fn each<T: HasRefs>(&mut self, base: &str, field: &str, items: &[T]) {
        for (i, item) in items.iter().enumerate() {
            item.refs(self, &idx(base, field, i));
        }
    }
}

/// A type whose fields may hold references.
pub(crate) trait HasRefs {
    fn refs(&self, r: &mut Refs, base: &str);

    fn collect_refs(&self) -> Refs {
        let mut r = Refs::default();
        self.refs(&mut r, "");
        r
    }
}

impl HasRefs for ClassDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.id(at(base, "basic_attack"), &self.basic_attack);
        r.each(base, "specs", &self.specs);
    }
}

impl HasRefs for SpecDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.opt(at(base, "basic_attack"), &self.basic_attack);
        r.ids(base, "kit", &self.kit);
        r.ids(base, "core", &self.core);
        r.id(at(base, "gambits"), &self.gambits);
        r.ids(base, "default_talents", &self.default_talents);
    }
}

impl HasRefs for RaceDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.ids(base, "allowed_classes", &self.allowed_classes);
        r.opt(at(base, "racial_trait"), &self.racial_trait);
        r.id(at(base, "names"), &self.names);
    }
}

impl HasRefs for TraitDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.opt(at(base, "aura"), &self.aura);
        if let Some(g) = &self.gambit_inject {
            g.refs(r, &at(base, "gambit_inject"));
        }
        if let Some(classes) = &self.filter.classes {
            r.ids(&at(base, "filter"), "classes", classes);
        }
    }
}

impl HasRefs for Gambit {
    fn refs(&self, r: &mut Refs, base: &str) {
        self.condition.refs(r, &at(base, "condition"));
        if let AbilityRef::Ability(id) = &self.ability {
            r.id(at(base, "ability"), id);
        }
        self.target.refs(r, &at(base, "target"));
    }
}

impl HasRefs for Condition {
    fn refs(&self, r: &mut Refs, base: &str) {
        match self {
            Condition::AuraMissingOn { aura, .. } => {
                r.id(at(base, "aura_missing_on.aura"), aura);
            }
            Condition::AuraPresentOn { aura, .. } => {
                r.id(at(base, "aura_present_on.aura"), aura);
            }
            Condition::AuraStacksBelow { aura, .. } => {
                r.id(at(base, "aura_stacks_below.aura"), aura);
            }
            Condition::CooldownReady { ability } => {
                r.id(at(base, "cooldown_ready.ability"), ability);
            }
            Condition::Not(inner) => inner.refs(r, &at(base, "not")),
            Condition::AllOf(list) => r.each(base, "all_of", list),
            Condition::AnyOf(list) => r.each(base, "any_of", list),
            Condition::Always
            | Condition::AllyHpBelowBp { .. }
            | Condition::SelfHpBelowBp { .. }
            | Condition::SelfHpAboveBp { .. }
            | Condition::SelfResourceBelowBp { .. }
            | Condition::SelfResourceAboveBp { .. }
            | Condition::EnemyCountGte { .. }
            | Condition::AllyCountGte { .. }
            | Condition::AuraHarmfulOn { .. }
            | Condition::TargetIsCasting
            | Condition::IsBossFight
            | Condition::EnemyNotTargetingSelf
            | Condition::CombatTickGte { .. }
            | Condition::EnemyHpBelowBp { .. } => {}
        }
    }
}

impl HasRefs for TargetSelector {
    fn refs(&self, r: &mut Refs, base: &str) {
        match self {
            TargetSelector::AuraMissingAlly { aura } => {
                r.id(at(base, "aura_missing_ally.aura"), aura);
            }
            TargetSelector::AuraMissingEnemy { aura } => {
                r.id(at(base, "aura_missing_enemy.aura"), aura);
            }
            TargetSelector::SelfUnit
            | TargetSelector::Tank
            | TargetSelector::LowestHpAlly
            | TargetSelector::LowestHpAllyBp
            | TargetSelector::RandomAlly
            | TargetSelector::AllAllies
            | TargetSelector::DeadAlly
            | TargetSelector::HighestThreatEnemy
            | TargetSelector::LowestHpEnemy
            | TargetSelector::HighestHpEnemy
            | TargetSelector::RandomEnemy
            | TargetSelector::CastingEnemy
            | TargetSelector::BossEnemy
            | TargetSelector::EnemyTargetingOther
            | TargetSelector::AllEnemies
            | TargetSelector::EnemiesUpTo { .. } => {}
        }
    }
}

impl HasRefs for GambitListDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.each(base, "gambits", &self.gambits);
    }
}

impl HasRefs for AbilityDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        // `replaces` is reserved; the v1 validator ignores it (spec 05 §9).
        r.each(base, "effects", &self.effects);
    }
}

impl HasRefs for Effect {
    fn refs(&self, r: &mut Refs, base: &str) {
        match self {
            Effect::ApplyAura { aura, .. } => r.id(at(base, "apply_aura.aura"), aura),
            Effect::RemoveAura { aura, .. } => r.opt(at(base, "remove_aura.aura"), aura),
            Effect::Summon { creature, .. } => r.id(at(base, "summon.creature"), creature),
            Effect::TriggerAbility { ability, .. } => {
                r.id(at(base, "trigger_ability.ability"), ability);
            }
            Effect::Chance { then, .. } => r.each(base, "chance.then", then),
            Effect::Conditional {
                condition,
                then,
                otherwise,
            } => {
                condition.refs(r, &at(base, "conditional.condition"));
                r.each(base, "conditional.then", then);
                r.each(base, "conditional.otherwise", otherwise);
            }
            Effect::Damage { .. }
            | Effect::Heal { .. }
            | Effect::Taunt
            | Effect::ModifyResource { .. }
            | Effect::Interrupt
            | Effect::Flee { .. }
            | Effect::Resurrect { .. }
            | Effect::Activate { .. }
            | Effect::ModifyThreat { .. } => {}
        }
    }
}

impl HasRefs for AuraDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.each(base, "modifiers", &self.modifiers);
        if let Some(p) = &self.periodic {
            p.refs(r, &at(base, "periodic"));
        }
        r.each(base, "triggers", &self.triggers);
    }
}

impl HasRefs for Modifier {
    fn refs(&self, r: &mut Refs, base: &str) {
        match self {
            Modifier::Gambit { gambit, .. } => gambit.refs(r, &at(base, "gambit.gambit")),
            Modifier::WhileAllyBelow { aura, .. } => {
                r.id(at(base, "while_ally_below.aura"), aura);
            }
            Modifier::GambitOverride { gambit_list } => {
                r.id(at(base, "gambit_override.gambit_list"), gambit_list);
            }
            _ => {}
        }
    }
}

impl HasRefs for Periodic {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.each(base, "effects", &self.effects);
    }
}

impl HasRefs for Trigger {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.each(base, "effects", &self.effects);
    }
}

impl HasRefs for BoonDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.id(at(base, "aura"), &self.aura);
        r.opt(at(base, "downside"), &self.downside);
    }
}

impl HasRefs for MissionDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.opt(at(base, "rewards.loot"), &self.rewards.loot);
    }
}

impl HasRefs for ModifierDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.opt(at(base, "on_party"), &self.on_party);
        r.opt(at(base, "on_enemies"), &self.on_enemies);
    }
}

impl HasRefs for TalentDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.id(at(base, "spec"), &self.spec);
        match &self.grant {
            TalentGrant::Aura(id) => r.id(at(base, "grant.aura"), id),
            TalentGrant::Ability(id) => r.id(at(base, "grant.ability"), id),
        }
    }
}

impl HasRefs for PolicyDef {
    fn refs(&self, _: &mut Refs, _: &str) {}
}

impl HasRefs for NamesDef {
    fn refs(&self, _: &mut Refs, _: &str) {}
}

impl HasRefs for DungeonDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        for (i, e) in self.pack_table.iter().enumerate() {
            r.id(at(&idx(base, "pack_table", i), "pack"), &e.pack);
        }
        for (i, e) in self.event_table.iter().enumerate() {
            let b = idx(base, "event_table", i);
            r.id(at(&b, "event"), &e.event);
            r.opt(at(&b, "pack_override"), &e.pack_override);
        }
        for (i, e) in self.prelude_events.iter().enumerate() {
            let b = idx(base, "prelude_events", i);
            r.id(at(&b, "event"), &e.event);
            r.opt(at(&b, "pack_override"), &e.pack_override);
        }
        for (i, seg) in self.segments.iter().enumerate() {
            let b = at(&idx(base, "segments", i), "node");
            match &seg.node {
                Some(Node::Boss(BossNode::Single(p))) => r.id(at(&b, "boss"), p),
                Some(Node::Boss(BossNode::Sequence(ps))) => r.ids(&b, "boss", ps),
                Some(Node::Event(e)) => r.opt(at(&b, "event"), e),
                Some(Node::Chest(l)) => r.id(at(&b, "chest"), l),
                Some(Node::Shrine(_) | Node::Exit) | None => {}
            }
        }
        r.id(at(base, "clear_loot"), &self.clear_loot);
        r.opt(at(base, "boss_loot_floor"), &self.boss_loot_floor);
        r.ids(base, "unlock_requires", &self.unlock_requires);
        r.ids(base, "unlocks_modifiers", &self.unlocks_modifiers);
    }
}

impl HasRefs for PackDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        for (i, u) in self.units.iter().enumerate() {
            r.id(at(&idx(base, "units", i), "creature"), &u.creature);
        }
        r.ids(base, "opening_auras", &self.opening_auras);
    }
}

impl HasRefs for EventDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        for (i, opt) in self.options.iter().enumerate() {
            let b = idx(base, "options", i);
            if let Some(Requirement::PartyHasClass(c)) = &opt.requirement {
                r.id(at(&b, "requirement.party_has_class"), c);
            }
            for (j, w) in opt.outcomes.iter().enumerate() {
                r.each(&idx(&b, "outcomes", j), "do", &w.actions);
            }
        }
    }
}

impl HasRefs for Outcome {
    fn refs(&self, r: &mut Refs, base: &str) {
        match self {
            Outcome::ApplyAura { aura, scope } => {
                r.id(at(base, "apply_aura.aura"), aura);
                if let OutcomeScope::Member(sel) = scope {
                    sel.refs(r, &at(base, "apply_aura.scope.member"));
                }
            }
            Outcome::Heal {
                scope: OutcomeScope::Member(sel),
                ..
            } => sel.refs(r, &at(base, "heal.scope.member")),
            Outcome::Loot { table } => r.id(at(base, "loot.table"), table),
            Outcome::Fight { pack, bonus_loot } => {
                r.id(at(base, "fight.pack"), pack);
                r.opt(at(base, "fight.bonus_loot"), bonus_loot);
            }
            Outcome::Vendor { stock, .. } => r.ids(base, "vendor.stock", stock),
            Outcome::Heal { .. } | Outcome::Gold { .. } | Outcome::OfferBoon | Outcome::Nothing => {
            }
        }
    }
}

impl HasRefs for CreatureDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        r.ids(base, "abilities", &self.abilities);
        r.id(at(base, "basic_attack"), &self.basic_attack);
        r.id(at(base, "gambits"), &self.gambits);
        r.opt(at(base, "loot"), &self.loot);
    }
}

impl HasRefs for LootTableDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        for (i, e) in self.entries.iter().enumerate() {
            let b = idx(base, "entries", i);
            r.opt(at(&b, "item"), &e.item);
            r.opt(at(&b, "reference"), &e.reference);
        }
    }
}

impl HasRefs for ItemDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        if let Some(classes) = &self.class_mask {
            r.ids(base, "class_mask", classes);
        }
        r.opt(at(base, "on_equip_aura"), &self.on_equip_aura);
        r.opt(at(base, "on_use_aura"), &self.on_use_aura);
    }
}

impl HasRefs for TuningDef {
    fn refs(&self, r: &mut Refs, base: &str) {
        match self {
            TuningDef::StatConversion(t) => {
                for (name, g) in &t.groups {
                    let b = at(base, &format!("groups.{name}"));
                    r.ids(&b, "classes", &g.classes);
                    r.ids(&b, "specs", &g.specs);
                }
            }
            TuningDef::GearPresets(t) => {
                for (name, set) in &t.sets {
                    r.ids(&at(base, &format!("sets.{name}")), "items", &set.items);
                }
            }
            _ => {}
        }
    }
}
