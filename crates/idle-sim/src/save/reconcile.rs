//! Content reconciliation on load: spec 11 §3.6. Tags: SAVE-050, SAVE-051.
//!
//! Saves outlive content packs. After migration every content id in the
//! state is resolved against the active content:
//!
//! - a hero's race, class or spec (roster or queued recruit): load fails
//!   with `CoreContentMissing`;
//! - an item: kept with `quarantined: true` (cleared again when the id
//!   resolves); one equipped on a roster hero goes to the bank (and off
//!   that hero's run copy). A random's or a queued recruit's item stays on
//!   it, quarantined: it was never the guild's to bank, and every rule
//!   that reads an item skips one content lacks;
//! - a picked talent: dropped, its tier back in `pending_talent_tiers`;
//! - anything the unfinished run names (dungeon, modifier, packs, boons,
//!   run auras, offer, queued outcomes, bonus loot, wipe site, a random's
//!   race/class/spec, the fight in progress): the run is abandoned, which
//!   banks its loot bag and gold (`[SAVE-051]`, done by `save::decode`).
//!
//! `Progress` keys (task 1.5.7) and policy rules hold no content ids yet.

use idle_content::ContentDb;
use idle_content::db::DefOf;
use idle_content::id::Id;
use idle_content::run::Outcome;
use serde::{Deserialize, Serialize};

use super::LoadError;
use super::combat::SavedCombat;
use crate::state::{
    GameState, Hero, HeroId, ItemInstance, ItemInstanceId, RunId, RunOffer, RunPhase, WipeSite,
};

/// Something reconciliation changed, to show the player once (§3.6).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LoadWarning {
    /// `def` is unknown: the item is kept, quarantined. `unequipped_from`
    /// names the roster hero it was taken off into the bank.
    ItemQuarantined {
        item: ItemInstanceId,
        def: String,
        unequipped_from: Option<HeroId>,
    },
    /// The talent is unknown: dropped, `tier` is pending again.
    TalentDropped {
        hero: HeroId,
        talent: String,
        tier: u8,
    },
    /// The run in progress names `missing`, which content lacks: it was
    /// abandoned, its loot and gold banked.
    RunAbandoned { run: RunId, missing: String },
}

fn has<K: DefOf>(content: &ContentDb, id: &Id<K>) -> bool {
    content.by_id(id).is_some()
}

/// The first id content lacks.
struct Missing<'a> {
    content: &'a ContentDb,
    first: Option<String>,
}

impl Missing<'_> {
    fn check<K: DefOf>(&mut self, id: &Id<K>) {
        if self.first.is_none() && !has(self.content, id) {
            self.first = Some(id.as_str().to_owned());
        }
    }

    fn hero(&mut self, h: &Hero) {
        self.check(&h.race);
        self.check(&h.class);
        self.check(&h.spec);
    }
}

/// Everything but the run: fails on a hero whose race, class or spec is
/// gone; quarantines items and drops talents otherwise.
pub(crate) fn reconcile(
    content: &ContentDb,
    state: &mut GameState,
) -> Result<Vec<LoadWarning>, LoadError> {
    let mut warnings = Vec::new();
    if let Some(guild) = state.guild.as_ref() {
        let heroes = guild
            .heroes
            .values()
            .chain(guild.pending_invites.iter().map(|c| &c.hero));
        for h in heroes {
            let mut m = Missing {
                content,
                first: None,
            };
            m.hero(h);
            if let Some(id) = m.first {
                return Err(LoadError::CoreContentMissing(id));
            }
        }
    }

    // Items.
    let mut unequipped: Vec<ItemInstanceId> = Vec::new();
    if let Some(guild) = state.guild.as_mut() {
        for i in &mut guild.bank.items {
            if flag(content, i) {
                warnings.push(quarantined(i, None));
            }
        }
        for h in guild.heroes.values_mut() {
            let gone: Vec<_> = h
                .equipment
                .iter()
                .filter(|(_, i)| !has(content, &i.def))
                .map(|(&s, _)| s)
                .collect();
            for slot in gone {
                if let Some(mut i) = h.equipment.remove(&slot) {
                    flag(content, &mut i);
                    warnings.push(quarantined(&i, Some(h.id)));
                    unequipped.push(i.id);
                    guild.bank.items.push(i);
                }
            }
        }
        for c in &mut guild.pending_invites {
            for i in c.hero.equipment.values_mut() {
                if flag(content, i) {
                    warnings.push(quarantined(i, None));
                }
            }
        }
    }
    if let Some(run) = state.run.as_mut() {
        for i in &mut run.loot_bag {
            if flag(content, i) {
                warnings.push(quarantined(i, None));
            }
        }
        for m in &mut run.party {
            // A guild member's run copy loses what its roster hero lost.
            m.hero.equipment.retain(|_, i| !unequipped.contains(&i.id));
            for i in m.hero.equipment.values_mut() {
                flag(content, i);
            }
        }
    }

    // Talents.
    let mut heroes: Vec<(&mut Hero, bool)> = Vec::new();
    if let Some(guild) = state.guild.as_mut() {
        heroes.extend(guild.heroes.values_mut().map(|h| (h, true)));
        heroes.extend(
            guild
                .pending_invites
                .iter_mut()
                .map(|c| (&mut c.hero, true)),
        );
    }
    if let Some(run) = state.run.as_mut() {
        heroes.extend(run.party.iter_mut().map(|m| (&mut m.hero, false)));
    }
    for (h, warn) in heroes {
        let (keep, gone): (Vec<_>, Vec<_>) =
            h.talents.drain(..).partition(|t| has(content, &t.talent));
        h.talents = keep;
        for t in gone {
            if !h.pending_talent_tiers.contains(&t.tier) {
                h.pending_talent_tiers.push(t.tier);
            }
            if warn {
                warnings.push(LoadWarning::TalentDropped {
                    hero: h.id,
                    talent: t.talent.as_str().to_owned(),
                    tier: t.tier,
                });
            }
        }
        h.pending_talent_tiers.sort_unstable();
    }
    Ok(warnings)
}

/// Sets `quarantined` from content; true when the item is unknown.
fn flag(content: &ContentDb, i: &mut ItemInstance) -> bool {
    i.quarantined = !has(content, &i.def);
    i.quarantined
}

fn quarantined(i: &ItemInstance, from: Option<HeroId>) -> LoadWarning {
    LoadWarning::ItemQuarantined {
        item: i.id,
        def: i.def.as_str().to_owned(),
        unequipped_from: from,
    }
}

/// Resolves the unfinished run and puts its fight back (`fight` from
/// `game.run.combat`). Returns the first id content lacks, if any: the
/// caller abandons the run. A finished run is left as it is: it has
/// settled already.
pub(crate) fn run_fight(
    content: &ContentDb,
    state: &mut GameState,
    fight: Option<&SavedCombat>,
) -> Option<String> {
    let run = state.run.as_mut()?;
    if matches!(run.phase, RunPhase::Finished(_)) {
        return None;
    }
    let mut m = Missing {
        content,
        first: None,
    };
    m.check(&run.dungeon);
    if let Some(id) = &run.modifier {
        m.check(id);
    }
    for p in &run.sequence_left {
        m.check(p);
    }
    for b in &run.boons_taken {
        m.check(&b.boon);
    }
    for a in &run.run_auras {
        m.check(&a.aura);
    }
    for member in &run.party {
        m.hero(&member.hero);
        for a in &member.run_auras {
            m.check(&a.aura);
        }
    }
    match &run.offer {
        Some(RunOffer::Boons(slate)) => {
            for o in slate {
                m.check(&o.boon);
                if let Some(d) = &o.downside {
                    m.check(d);
                }
            }
        }
        Some(RunOffer::Event {
            event,
            pack_override,
        }) => {
            m.check(event);
            if let Some(p) = pack_override {
                m.check(p);
            }
        }
        Some(RunOffer::Vendor { stock, .. }) => {
            for i in stock {
                m.check(i);
            }
        }
        Some(RunOffer::Talent { talents, .. }) => {
            for t in talents {
                m.check(t);
            }
        }
        Some(RunOffer::Invite(_)) | None => {}
    }
    for q in &run.outcome_left {
        m.check(&q.event);
        match &q.action {
            Outcome::ApplyAura { aura, .. } => m.check(aura),
            Outcome::Loot { table } => m.check(table),
            Outcome::Fight { pack, bonus_loot } => {
                m.check(pack);
                if let Some(l) = bonus_loot {
                    m.check(l);
                }
            }
            Outcome::Vendor { stock, .. } => {
                for i in stock {
                    m.check(i);
                }
            }
            Outcome::Gold { .. } | Outcome::Heal { .. } | Outcome::OfferBoon | Outcome::Nothing => {
            }
        }
    }
    if let Some(l) = &run.pending_bonus_loot {
        m.check(l);
    }
    match &run.site {
        Some(WipeSite::Boss { pack } | WipeSite::Random { pack }) => m.check(pack),
        Some(WipeSite::Event { event }) => m.check(event),
        None => {}
    }
    if let Some(id) = m.first {
        return Some(id);
    }
    match fight {
        Some(f) => match f.intern(content) {
            Ok(c) => {
                run.combat = Some(c);
                None
            }
            Err(id) => Some(id),
        },
        // A fight in progress that the save does not have (hand-edited).
        None if run.phase == RunPhase::InCombat => Some("game.run.combat".to_owned()),
        None => None,
    }
}
