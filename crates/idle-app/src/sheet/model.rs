//! What the hero sheet says, with no Bevy (spec 10 §3.7, spec 08 §3.3, §3.4): the stat table, the slot
//! grid, the talent tiers, what the bank holds that the hero can wear, the lifetime stats.
//!
//! Who can wear what is the sim's answer (`ItemView.contributions`: every roster hero who could equip
//! the item now), never worked out here (`[PRES-050]`, `[ARCH-040]`). A talent tier's options are
//! content's display data for the hero's spec (ADR-0047); whether a pick is valid is `PickTalent`'s to say.

use idle_content::ContentDb;
use idle_content::id::kind;
use idle_content::progression::{Slot, TalentDef};
use idle_sim::snapshot::{HeroView, InventoryView, ItemView};
use idle_sim::state::HeroId;
use idle_sim::stats::StatBlock;

use crate::tooltips::{HeroNames, percent_bp, resource_label};

/// Every slot, in `Slot`'s order (spec 08 §3.4).
pub const SLOTS: [Slot; 17] = [
    Slot::Head,
    Slot::Shoulder,
    Slot::Chest,
    Slot::Wrist,
    Slot::Hands,
    Slot::Waist,
    Slot::Legs,
    Slot::Feet,
    Slot::Neck,
    Slot::Back,
    Slot::Finger1,
    Slot::Finger2,
    Slot::Trinket1,
    Slot::Trinket2,
    Slot::MainHand,
    Slot::OffHand,
    Slot::Ranged,
];

pub fn slot_label(slot: Slot) -> &'static str {
    match slot {
        Slot::Head => "Head",
        Slot::Shoulder => "Shoulder",
        Slot::Chest => "Chest",
        Slot::Wrist => "Wrist",
        Slot::Hands => "Hands",
        Slot::Waist => "Waist",
        Slot::Legs => "Legs",
        Slot::Feet => "Feet",
        Slot::Neck => "Neck",
        Slot::Back => "Back",
        Slot::Finger1 => "Finger",
        Slot::Finger2 => "Finger",
        Slot::Trinket1 => "Trinket",
        Slot::Trinket2 => "Trinket",
        Slot::MainHand => "Main Hand",
        Slot::OffHand => "Off Hand",
        Slot::Ranged => "Ranged",
    }
}

fn def<'a, K: idle_content::DefOf>(db: &'a ContentDb, id: &str) -> Option<&'a K::Def> {
    db.table::<K>().key_str(id).map(|key| db.get(key))
}

/// The word for a hero's pool: the spec's own resource, else the class's.
pub fn resource_of(db: &ContentDb, hero: &HeroView) -> String {
    def::<kind::Spec>(db, &hero.spec)
        .and_then(|s| s.resource)
        .or_else(|| def::<kind::Class>(db, &hero.class).map(|c| c.resource))
        .map_or("Resource", resource_label)
        .to_owned()
}

/// The stat table (spec 04 §3.1): our own seven stats, then speed, as label and value.
pub fn stat_rows(stats: &StatBlock, resource: &str) -> Vec<(String, String)> {
    vec![
        ("Health".to_owned(), stats.health.to_string()),
        (resource.to_owned(), stats.resource_max.to_string()),
        ("Attack Power".to_owned(), stats.attack_power.to_string()),
        ("Spell Power".to_owned(), stats.spell_power.to_string()),
        ("Armor".to_owned(), stats.armor.to_string()),
        ("Haste".to_owned(), percent_bp(stats.haste_bp)),
        ("Crit".to_owned(), percent_bp(stats.crit_bp)),
        ("Speed".to_owned(), percent_bp(stats.speed_bp)),
    ]
}

/// Lifetime stats (spec 07 §3.9), as label and value.
pub fn lifetime_rows(hero: &HeroView) -> Vec<(String, String)> {
    let l = &hero.lifetime;
    vec![
        ("Runs".to_owned(), l.runs.to_string()),
        ("Clears".to_owned(), l.clears.to_string()),
        ("Kills".to_owned(), l.kills.to_string()),
        ("Deaths".to_owned(), l.deaths.to_string()),
        ("Damage done".to_owned(), l.damage_done.to_string()),
        ("Healing done".to_owned(), l.healing_done.to_string()),
        ("Damage taken".to_owned(), l.damage_taken.to_string()),
    ]
}

/// One talent tier as the sheet shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TierRow {
    /// Taken: the talent's id.
    Picked { tier: u8, talent: String },
    /// Reached and waiting: the spec's options at that tier, in content order (`PickTalent`).
    Pending { tier: u8, options: Vec<String> },
    /// Not reached yet.
    Ahead { tier: u8 },
}

/// The spec's talents at a tier, in content order.
pub fn options<'a>(db: &'a ContentDb, spec: &str, tier: u8) -> Vec<&'a TalentDef> {
    db.table::<kind::Talent>()
        .iter()
        .map(|(_, t)| t)
        .filter(|t| t.spec.as_str() == spec && t.tier == tier)
        .collect()
}

/// Every tier in `tuning:progression`, taken, waiting or ahead (spec 08 §3.3).
pub fn tier_rows(db: &ContentDb, hero: &HeroView) -> Vec<TierRow> {
    db.tuning()
        .progression
        .talent_tiers
        .iter()
        .map(|&tier| {
            if let Some(picked) = hero.talents.iter().find(|t| t.tier == tier) {
                TierRow::Picked {
                    tier,
                    talent: picked.talent.clone(),
                }
            } else if hero.pending_talent_tiers.contains(&tier) {
                TierRow::Pending {
                    tier,
                    options: options(db, &hero.spec, tier)
                        .into_iter()
                        .map(|t| t.id.as_str().to_owned())
                        .collect(),
                }
            } else {
                TierRow::Ahead { tier }
            }
        })
        .collect()
}

/// The bank items this hero can put on now, by the sim's word, the biggest upgrade first, then in bank
/// order.
pub fn wearable(inventory: &InventoryView, hero: HeroId) -> Vec<&ItemView> {
    let mut items: Vec<&ItemView> = inventory
        .items
        .iter()
        .filter(|i| !i.quarantined && i.contributions.iter().any(|c| c.hero == hero))
        .collect();
    items.sort_by_key(|i| {
        std::cmp::Reverse(
            i.upgrades
                .iter()
                .find(|u| u.hero == hero)
                .map_or(i64::MIN, |u| u.delta),
        )
    });
    items
}

/// The item's upgrade for this hero, as the marker says it: "+42".
pub fn upgrade_mark(item: &ItemView, hero: HeroId) -> Option<String> {
    item.upgrades
        .iter()
        .find(|u| u.hero == hero)
        .map(|u| format!("Upgrade +{}", u.delta))
}

/// The roster, for the item tooltip's names and resources.
pub struct Roster<'a> {
    pub db: &'a ContentDb,
    pub heroes: &'a [HeroView],
}

impl HeroNames for Roster<'_> {
    fn name(&self, hero: HeroId) -> String {
        self.heroes
            .iter()
            .find(|h| h.id == hero)
            .map_or_else(|| "someone gone".to_owned(), |h| h.name.clone())
    }

    fn resource(&self, hero: HeroId) -> String {
        self.heroes
            .iter()
            .find(|h| h.id == hero)
            .map_or_else(|| "Resource".to_owned(), |h| resource_of(self.db, h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_slots_order() {
        let mut sorted = SLOTS;
        sorted.sort();
        assert_eq!(sorted, SLOTS);
    }

    #[test]
    fn stats_read_in_words() {
        let stats = StatBlock {
            health: 900,
            resource_max: 100,
            attack_power: 120,
            spell_power: 0,
            armor: 1500,
            haste_bp: 250,
            crit_bp: 500,
            speed_bp: 10_250,
        };
        let rows = stat_rows(&stats, "Rage");
        assert_eq!(rows[1], ("Rage".to_owned(), "100".to_owned()));
        assert_eq!(rows[5].1, "2.5%");
        assert_eq!(rows[7].1, "102.5%");
    }
}
