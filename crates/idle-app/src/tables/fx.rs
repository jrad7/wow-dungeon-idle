//! Spell and aura visuals by id (spec 10 §3.6, `[ABIL-033]`, ADR-0047 D2), read from the pack once. The
//! sim never reads them; events carry only the ids.
//!
//! An ability's visual is its own `visual.spell_visual`. An aura has none in content, so it takes the
//! visual of an ability that applies it, the first in the pack's order with a visual, as the client hangs
//! a spell's state kit on the spell's own visual. What has no visual at all, 24 abilities (task 4.0.6's
//! report) and every aura nothing applies with one, is `school:<school>`: the stub's school colour, and
//! nothing on an engine.

use std::collections::BTreeMap;

use idle_content::common::School;
use idle_content::id::kind;
use idle_content::{ContentDb, Effect};
use idle_render::SpellVisualRef;

/// Visuals by content id.
#[derive(Clone, Debug, Default)]
pub struct Visuals {
    abilities: BTreeMap<String, SpellVisualRef>,
    auras: BTreeMap<String, SpellVisualRef>,
}

impl Visuals {
    pub fn of(content: &ContentDb) -> Self {
        let mut abilities = BTreeMap::new();
        let mut auras = BTreeMap::new();
        for (_, ability) in content.table::<kind::Ability>().iter() {
            let visual = match ability.visual.spell_visual {
                0 => SpellVisualRef::school(school_name(ability.school)),
                id => SpellVisualRef::visual(id),
            };
            if visual.visual_id().is_some() {
                let mut applied = Vec::new();
                auras_applied(&ability.effects, &mut applied);
                for aura in applied {
                    auras.entry(aura).or_insert_with(|| visual.clone());
                }
            }
            abilities.insert(ability.id.as_str().to_owned(), visual);
        }
        for (_, aura) in content.table::<kind::Aura>().iter() {
            auras
                .entry(aura.id.as_str().to_owned())
                .or_insert_with(|| SpellVisualRef::school(school_name(aura.school)));
        }
        Self { abilities, auras }
    }

    /// An ability's visual. `None` only for an id the pack does not have.
    pub fn ability(&self, ability: &str) -> Option<&SpellVisualRef> {
        self.abilities.get(ability)
    }

    /// An aura's visual. `None` only for an id the pack does not have.
    pub fn aura(&self, aura: &str) -> Option<&SpellVisualRef> {
        self.auras.get(aura)
    }
}

/// Every aura `effects` can apply, through chances and conditions, in order.
fn auras_applied(effects: &[Effect], into: &mut Vec<String>) {
    for effect in effects {
        match effect {
            Effect::ApplyAura { aura, .. } => into.push(aura.as_str().to_owned()),
            Effect::Chance { then, .. } => auras_applied(then, into),
            Effect::Conditional {
                then, otherwise, ..
            } => {
                auras_applied(then, into);
                auras_applied(otherwise, into);
            }
            _ => {}
        }
    }
}

/// A school as content writes it.
pub const fn school_name(school: School) -> &'static str {
    match school {
        School::Physical => "physical",
        School::Holy => "holy",
        School::Fire => "fire",
        School::Nature => "nature",
        School::Frost => "frost",
        School::Shadow => "shadow",
        School::Arcane => "arcane",
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn db() -> ContentDb {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        idle_content::load_dir(path).expect("the base pack")
    }

    const SCHOOLS: [School; 7] = [
        School::Physical,
        School::Holy,
        School::Fire,
        School::Nature,
        School::Frost,
        School::Shadow,
        School::Arcane,
    ];

    #[test]
    fn a_schools_name_is_contents_and_the_renderers_know_it() {
        for school in SCHOOLS {
            let serde = serde_json::to_value(school).expect("a school");
            assert_eq!(serde.as_str(), Some(school_name(school)));
            assert!(idle_render::tile::school_rgb(school_name(school)).is_some());
        }
    }

    // [ABIL-033] Presentation looks the visual up by the id on the event: every ability and aura in the
    // pack has one, and a visual is the ability's own.
    #[test]
    fn every_ability_and_aura_has_a_visual() {
        let content = db();
        let visuals = Visuals::of(&content);
        let (mut rows, mut schools) = (0, 0);
        for (_, ability) in content.table::<kind::Ability>().iter() {
            let visual = visuals.ability(ability.id.as_str()).expect("a visual");
            match ability.visual.spell_visual {
                0 => {
                    assert_eq!(visual.school_name(), Some(school_name(ability.school)));
                    schools += 1;
                }
                id => {
                    assert_eq!(visual.visual_id(), Some(id));
                    rows += 1;
                }
            }
        }
        // Task 4.0.6's report: 24 abilities with visual 0, plus Shadowfang Keep's two triggered
        // drain heals (issue #31, I31.8), Lorgus Jett's Lightning Shield zap (issue #32, I32.3),
        // Razorfen Kraul's Shoot, whose spell 6660 has no visual (issue #40, I40.4), and the Thorned
        // modifier's prick, a nature hit like WC's Thorns (issue #40, I40.5), and Glutton's Disease
        // Cloud tick, fired by his opening aura (issue #46, I46.4), and Zul'Farrak's two triggered
        // drain heals, Blood Leech's and Soul Bite's (issue #48, I48.2), and the nature auto
        // attack Noxxion and his Spawn swing, a white hit like `ability:creature.melee` (issue #49,
        // I49.6), and the fire auto attack the Fireguards swing (issue #53, I53.5), and Solakar
        // Flamewreath's burn on a melee attacker, fired by his aura (issue #54, I54.8), and the
        // frost auto attack Hydrospawn and his Hydrolings swing (issue #55, I55.3), and the arcane
        // auto attack Dire Maul: West's arcane elementals swing (I55.5), and Stomper Kreeg's Drunken
        // Rage, whose spell 22835 has no visual (I55.9), and Captain Kromcrush's Retaliation
        // counterattack, fired by his aura (I55.10), and Marduk Blackpool's Defiling Aura pulse,
        // fired by his opening aura (issue #56, I56.4), and Magistrate Barthilas' Draining Blow
        // heal, triggered by the blow (issue #57, I57.6), and the Service Entrance's two triggered
        // drain heals, Soul Tap's and Drain Life's, and the shadow auto attack Baroness Anastari
        // swings (I57.7).
        assert_eq!(schools, 44, "{rows} with a row");
        for (_, aura) in content.table::<kind::Aura>().iter() {
            assert!(visuals.aura(aura.id.as_str()).is_some(), "{}", aura.id);
        }
        assert_eq!(visuals.ability("ability:nobody.nothing"), None);
        assert_eq!(visuals.aura("aura:nothing"), None);
    }

    // An aura wears the visual of an ability that applies it, else its own school.
    #[test]
    fn an_aura_wears_its_abilitys_visual() {
        let content = db();
        let visuals = Visuals::of(&content);
        let (mut borrowed, mut own) = (0, 0);
        for (_, aura) in content.table::<kind::Aura>().iter() {
            let visual = visuals.aura(aura.id.as_str()).expect("a visual");
            let appliers: Vec<u32> = content
                .table::<kind::Ability>()
                .iter()
                .filter(|(_, ability)| ability.visual.spell_visual != 0)
                .filter(|(_, ability)| {
                    let mut applied = Vec::new();
                    auras_applied(&ability.effects, &mut applied);
                    applied.iter().any(|id| id == aura.id.as_str())
                })
                .map(|(_, ability)| ability.visual.spell_visual)
                .collect();
            match appliers.first() {
                Some(first) => {
                    assert_eq!(visual.visual_id(), Some(*first), "{}", aura.id);
                    borrowed += 1;
                }
                None => {
                    assert_eq!(visual.school_name(), Some(school_name(aura.school)));
                    own += 1;
                }
            }
        }
        assert!(borrowed > 0 && own > 0, "{borrowed} borrowed, {own} own");
    }
}
