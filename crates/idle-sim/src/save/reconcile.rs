//! Content reconciliation on load: spec 11 §3.6. Tags: SAVE-050, SAVE-051.
//!
//! Saves outlive content packs. After migration every content id in the
//! state is resolved against the active content:
//!
//! - a hero's race, class or spec (roster or queued recruit): load fails
//!   with `CoreContentMissing`;
//! - an item: kept with `quarantined: true` (cleared again when the id
//!   resolves); one equipped on a roster hero goes to that hero's own
//!   inventory (`[PROG-058]`, and off that hero's run copy). A random's or a
//!   queued recruit's item stays on it, quarantined, and every rule
//!   that reads an item skips one content lacks;
//! - a picked talent: dropped, its tier back in `pending_talent_tiers`;
//! - anything the unfinished run names (dungeon, modifier, packs, boons,
//!   run auras, offer, queued outcomes, bonus loot, wipe site, a random's
//!   race/class/spec, the fight in progress): the run is abandoned, which
//!   banks its loot bag and gold (`[SAVE-051]`, done by `save::decode`);
//! - a settled run's pending invite: a random whose race, class or spec is
//!   gone cannot be accepted or queued (those options are disabled), and
//!   a pending talent pick offering a talent that is gone is asked again;
//! - an unfinished run's pending `EventDecision` whose option labels are
//!   not the event's current ones (content added, removed or reordered
//!   options since the save) is asked again from content (task 1.8.5), so
//!   an answer never picks a different option than the one shown.
//! - a saved vendor stock, open or queued, that breaks the content stock
//!   rule (`idle_content::run::stock_group_clash`) loses the later item of
//!   each clash; an open visit is asked again (task 1.8.11), so every item
//!   greys and the visit ends.
//!
//! - a hero's own gambit list (`Hero.gambit_overrides`, `[COMBAT-075]`):
//!   a rule that breaks a content gambit rule is dropped; an empty list
//!   goes back to the spec default. A fight in progress rebuilds a hero
//!   unit's rules from the reconciled list when it held a dropped rule.
//!
//! - `Progress` keys (task 1.5.7): an unknown dungeon or modifier is kept
//!   as a string (spec 11 §3.6 table); nothing reads it while content
//!   lacks it. Every load adds the `unlocks_modifiers` of every dungeon
//!   the save has cleared ([`unlocks`], ADR-0031 (2)): a save from before
//!   format 5, and an unlock a content update added after the clear.
//!
//! - guild missions (issue #61, spec 07 §3.10): a board offer content
//!   lacks is dropped; an active mission loses heroes not on the roster,
//!   and is dropped (`MissionDropped`, no reward) when its def is gone or no
//!   hero is left.
//!
//! - learned abilities (issue #68, spec 05 §5.3): one content lacks, or no
//!   longer in the hero's spec pool, is dropped (`AbilityDropped`); then
//!   [`abilities`] refills every hero to the count its level gives, on the
//!   `ability` stream in a fixed order (roster by `HeroId`, queued
//!   candidates, the run's randoms by slot), which is also how a format-14
//!   save's heroes get theirs (`[SAVE-071]`).
//!
//! - `Settings.policy` (task 1.2.8): held to the rules `SetPolicy` holds
//!   a policy to (`[SIM-003]`, `[SIM-041]`). A repeated kind's later
//!   entries are dropped; a rule `idle_content::policy::check_rules`
//!   rejects is dropped; a kind left with no rule (or saved with none)
//!   goes back to its content default. Policy rules hold no content ids.

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::db::DefOf;
use idle_content::id::{Id, ItemId};
use idle_content::run::Outcome;
use serde::{Deserialize, Serialize};

use super::LoadError;
use super::combat::SavedCombat;
use crate::combat::unit::{Combat, GambitSource, UnitSource};
use crate::state::{
    Choice, ChoiceContext, GameState, Hero, HeroId, InviteOption, ItemInstance, ItemInstanceId,
    MissionId, Run, RunId, RunOffer, RunPhase, WipeSite,
};

/// Something reconciliation changed, to show the player once (§3.6).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LoadWarning {
    /// `def` is unknown: the item is kept, quarantined. `unequipped_from`
    /// names the roster hero it was taken off into its own inventory
    /// (`[PROG-058]`).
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
    /// The settled run's pending invite names a random whose race, class
    /// or spec content lacks: its accept and queue options are disabled.
    RecruitUnavailable { run: RunId, missing: String },
    /// The settled run's pending talent pick offered `talent`, which
    /// content lacks: the pick is asked again.
    TalentOfferRenewed {
        hero: HeroId,
        tier: u8,
        talent: String,
    },
    /// The unfinished run's pending choice for `event` listed other options
    /// than the event has now (`saved` labels vs `now`): it is asked again
    /// from content.
    EventOptionsRenewed {
        run: RunId,
        event: String,
        saved: Vec<String>,
        now: Vec<String>,
    },
    /// The unfinished run's pending `LootRoll` offered other answers than a
    /// loot roll has now (`saved` labels, e.g. issue #7's Roll/Pass; spec 08
    /// §3.7 `[PROG-054]`): it is asked again for the same held item.
    LootRollRenewed { run: RunId, saved: Vec<String> },
    /// A vendor stock the unfinished run saved, open or queued, broke the
    /// content stock rule: the `removed` items are off sale, `kept` stays.
    VendorStockTrimmed {
        run: RunId,
        removed: Vec<String>,
        kept: Vec<String>,
    },
    /// Rule `index` (in the saved order) of the hero's own gambit list
    /// broke a content gambit rule: dropped. `problems` are `field: why`.
    GambitRuleDropped {
        hero: HeroId,
        index: u32,
        problems: Vec<String>,
    },
    /// The hero's own gambit list was empty, or nothing in it survived:
    /// the hero uses its spec's default list again.
    GambitsReset { hero: HeroId },
    /// `Settings.policy.kinds[index]` repeated an earlier entry's choice
    /// kind: dropped (the first entry for a kind is the one kept).
    PolicyKindRepeated { kind: ChoiceKind, index: u32 },
    /// Rule `index` (in the saved order) of the player's policy for `kind`
    /// broke a content policy rule: dropped. `problems` are `field: why`.
    PolicyRuleDropped {
        kind: ChoiceKind,
        index: u32,
        problems: Vec<String>,
    },
    /// The player's policy for `kind` had no rule, or nothing in it
    /// survived: the kind uses its content default again (`[SIM-041]`).
    PolicyReset { kind: ChoiceKind },
    /// An active mission whose def content lacks, or with no hero left on
    /// the roster, was dropped: its heroes are free, with no reward (spec 07
    /// §3.10, issue #61).
    MissionDropped { mission: MissionId, def: String },
    /// A learned ability content lacks, or that is no longer in the hero's
    /// spec pool, was dropped; the refill replaced it (spec 05 §5.3, issue
    /// #68).
    AbilityDropped { hero: HeroId, ability: String },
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

/// Run on every load (ADR-0031 (2)): adds the `unlocks_modifiers` of each
/// dungeon in `Progress.cleared` that content has, as its first clear would
/// have (`[PROG-061]`), so `unlocked_modifiers` holds them all: a format-4
/// save's (format 5 added the set) and an unlock a content update added
/// to a dungeon already cleared. No `ModifierUnlocked` (the clear was
/// before the load).
pub(crate) fn unlocks(content: &ContentDb, state: &mut GameState) {
    let progress = &mut state.progress;
    for dungeon in progress.cleared.keys() {
        if let Some(def) = content.by_id(dungeon) {
            progress
                .unlocked_modifiers
                .extend(def.unlocks_modifiers.iter().cloned());
        }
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
            for i in &mut h.inventory {
                if flag(content, i) {
                    warnings.push(quarantined(i, None));
                }
            }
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
                    h.inventory.push(i);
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
        // A held boss item content lost is not rolled for: into the bag,
        // quarantined (`[PROG-056]`'s keep-the-loot rule); [`pending_roll`]
        // re-asks a `LootRoll` that was about it.
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut run.loot_rolls)
            .into_iter()
            .partition(|i| has(content, &i.def));
        run.loot_rolls = keep;
        for mut i in gone {
            flag(content, &mut i);
            warnings.push(quarantined(&i, None));
            run.loot_bag.push(i);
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
    for (h, warn) in heroes_mut(state) {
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

    // The player's gambit list (`[COMBAT-075]`).
    for (h, warn) in heroes_mut(state) {
        let found = gambits(content, h);
        if warn {
            warnings.extend(found);
        }
    }

    warnings.extend(abilities(content, state));
    warnings.extend(policy(state));
    warnings.extend(missions(content, state));
    offline_recruit(state);
    Ok(warnings)
}

/// Learned abilities (spec 11 §3.6, issue #68): drop what content lacks or
/// the spec's pool no longer lists, then refill every hero to the count its
/// level gives (`[ABIL-063]`, silently), in the order the spec fixes so a
/// load is deterministic (`[SAVE-071]`): roster heroes by `HeroId`, queued
/// candidates in queue order, then the run's party by slot, where a guild
/// member's copy takes its roster hero's list when that one is longer (a
/// format-14 save, or abilities content dropped), and then its own refill.
fn abilities(content: &ContentDb, state: &mut GameState) -> Vec<LoadWarning> {
    let mut warnings = Vec::new();
    for (h, warn) in heroes_mut(state) {
        let pool = content.by_id(&h.spec).map(|s| &s.kit);
        let (keep, gone): (Vec<_>, Vec<_>) = h.abilities.drain(..).partition(|a| {
            has(content, &a.ability) && pool.is_some_and(|p| p.contains(&a.ability))
        });
        h.abilities = keep;
        if warn {
            warnings.extend(gone.into_iter().map(|a| LoadWarning::AbilityDropped {
                hero: h.id,
                ability: a.ability.as_str().to_owned(),
            }));
        }
    }
    let rng = &mut state.rng;
    if let Some(guild) = state.guild.as_mut() {
        for h in guild.heroes.values_mut() {
            crate::progression::abilities::refill(content, rng, h);
        }
        for c in &mut guild.pending_invites {
            crate::progression::abilities::refill(content, rng, &mut c.hero);
        }
    }
    if let Some(run) = state.run.as_mut() {
        for m in &mut run.party {
            // The run copy is ahead of its roster hero when the run's
            // level-ups taught it more (`[PROG-071]`, copied back at settle):
            // it keeps its own list then.
            if let Some(h) = m
                .guild_hero()
                .and_then(|id| state.guild.as_ref()?.heroes.get(&id))
                .filter(|h| h.abilities.len() > m.hero.abilities.len())
            {
                m.hero.abilities.clone_from(&h.abilities);
            }
            crate::progression::abilities::refill(content, rng, &mut m.hero);
        }
    }
    warnings
}

/// An `OfflineRecruit` pending in a save from before issue #65: online the
/// hub no longer leaves one up (spec 07 §3.7, `[GUILD-054]`), so it is
/// withdrawn and its candidate stays queued, for the player to answer with
/// `AnswerCandidate`, and the old save does not freeze (`[SIM-042]`). No
/// warning: nothing is lost.
fn offline_recruit(state: &mut GameState) {
    if state
        .pending_choice
        .as_ref()
        .is_some_and(|c| c.kind == idle_content::common::ChoiceKind::OfflineRecruit)
    {
        state.pending_choice = None;
        if let Some(guild) = state.guild.as_mut() {
            guild.offer = None;
        }
    }
}

/// Guild missions and the board (spec 11 §3.6, issue #61): an offer content
/// lacks leaves the board; a mission hero not on the roster leaves the
/// mission; a mission whose def content lacks, or with no hero left, is
/// dropped with no reward.
fn missions(content: &ContentDb, state: &mut GameState) -> Vec<LoadWarning> {
    let mut warnings = Vec::new();
    let Some(guild) = state.guild.as_mut() else {
        return warnings;
    };
    guild.mission_board.offers.retain(|o| has(content, o));
    let roster = guild.roster.clone();
    guild.missions.retain_mut(|m| {
        m.heroes.retain(|h| roster.contains(h));
        let keep = !m.heroes.is_empty() && has(content, &m.def);
        if !keep {
            warnings.push(LoadWarning::MissionDropped {
                mission: m.id,
                def: m.def.as_str().to_owned(),
            });
        }
        keep
    });
    warnings
}

/// `Settings.policy` is save data `SetPolicy` may never have checked (an
/// older build, a hand edit), so it is held to the same rules on load
/// (`[SIM-003]`, `[SIM-041]`; spec 11 §3.6, change log 1.2.8). Load never
/// fails on it: a repeated kind keeps its first entry, a rule
/// `check_rules` rejects is dropped, and a kind left with no rule is
/// removed from the list, so its content default answers it again (as a
/// gambit list left empty goes back to the spec default).
fn policy(state: &mut GameState) -> Vec<LoadWarning> {
    let mut warnings = Vec::new();
    let saved = std::mem::take(&mut state.settings.policy.kinds);
    let mut keep: Vec<crate::state::KindPolicy> = Vec::with_capacity(saved.len());
    // Every kind already met, kept or reset: the first entry for a kind is
    // the one held to the rules, so a later one is a repeat either way.
    let mut seen: Vec<ChoiceKind> = Vec::with_capacity(saved.len());
    for (i, mut entry) in saved.into_iter().enumerate() {
        let kind = entry.choice;
        if seen.contains(&kind) {
            warnings.push(LoadWarning::PolicyKindRepeated {
                kind,
                index: u32::try_from(i).unwrap_or(u32::MAX),
            });
            continue;
        }
        seen.push(kind);
        let problems = idle_content::policy::check_rules(kind, &entry.rules);
        let rules = std::mem::take(&mut entry.rules);
        for (r, rule) in rules.into_iter().enumerate() {
            let found: Vec<String> = problems
                .iter()
                .filter(|p| p.rule() == Some(r))
                .map(|p| format!("{}: {p}", p.path()))
                .collect();
            if found.is_empty() {
                entry.rules.push(rule);
            } else {
                warnings.push(LoadWarning::PolicyRuleDropped {
                    kind,
                    index: u32::try_from(r).unwrap_or(u32::MAX),
                    problems: found,
                });
            }
        }
        if entry.rules.is_empty() {
            warnings.push(LoadWarning::PolicyReset { kind });
        } else {
            keep.push(entry);
        }
    }
    state.settings.policy.kinds = keep;
    warnings
}

/// Every hero the state holds, roster and queued recruits first (`true`:
/// warn about them), then the run's copies (`false`: a guild member's copy
/// repeats its roster hero; a random has no list of its own).
fn heroes_mut(state: &mut GameState) -> Vec<(&mut Hero, bool)> {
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
    heroes
}

/// `Hero.gambit_overrides` is save data the content validator never saw:
/// each rule is held to the validator's gambit rules (spec 04 §6, via
/// `idle_content::player_gambit_problems`: ids resolve, condition depth,
/// every `ally_hp_below_bp.count` can hold and fail for the units its `who`
/// names, the ability is the hero's: kit, talent grants, basic attack, or a
/// trait's injected rule) and dropped when it breaks one. A list left
/// empty would only ever basic-attack, so the hero goes back to its spec's
/// default list (as a policy kind left with no rule gets its defaults,
/// `[SIM-041]`).
fn gambits(content: &ContentDb, h: &mut Hero) -> Vec<LoadWarning> {
    let mut warnings = Vec::new();
    let Some(list) = h.gambit_overrides.take() else {
        return warnings;
    };
    let mut keep = Vec::with_capacity(list.len());
    for (i, g) in list.into_iter().enumerate() {
        let problems = idle_content::player_gambit_problems(content, &h.spec, &h.traits, &g);
        if problems.is_empty() {
            keep.push(g);
        } else {
            warnings.push(LoadWarning::GambitRuleDropped {
                hero: h.id,
                index: u32::try_from(i).unwrap_or(u32::MAX),
                problems: problems
                    .into_iter()
                    .map(|p| format!("{}: {}", p.field, p.message))
                    .collect(),
            });
        }
    }
    if keep.is_empty() {
        warnings.push(LoadWarning::GambitsReset { hero: h.id });
    } else {
        h.gambit_overrides = Some(keep);
    }
    warnings
}

/// A fight in progress holds each hero unit's rules as its start built
/// them, so a player rule `gambits` just dropped (or a list it reset to the
/// default) is still live there. Such a unit's rules are rebuilt from the
/// reconciled hero, as the next fight would build them
/// (`combat::setup::hero_gambits`); the rules an expired aura left behind
/// (`[ABIL-026]`) are kept after them. A unit whose player rules all
/// survived is left as saved, so a clean save plays on identically.
fn live_player_rules(content: &ContentDb, run: &Run, combat: &mut Combat) {
    let mut members = None;
    // Only the rules are read; the aura times do not matter here.
    let now = combat.started;
    for unit in &mut combat.units {
        let UnitSource::Hero { slot, .. } = unit.source else {
            continue;
        };
        let slot = usize::from(slot);
        let Some(p) = run.party.get(slot) else {
            continue;
        };
        let list = p.hero.gambit_overrides.as_deref().unwrap_or(&[]);
        let stale = unit
            .gambits
            .iter()
            .any(|g| g.source == GambitSource::Player && !list.contains(&g.rule));
        if !stale {
            continue;
        }
        let members =
            members.get_or_insert_with(|| crate::run::encounter::members(content, run, now));
        let Some(m) = members.get(slot) else {
            continue;
        };
        let left: Vec<_> = unit
            .gambits
            .drain(..)
            .filter(|g| matches!(g.source, GambitSource::Aura(_)))
            .collect();
        unit.gambits = crate::combat::setup::hero_gambits(content, m);
        unit.gambits.extend(left);
    }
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

/// A settled run is left as it is, but its pending invite must not recruit
/// a random whose race, class or spec content lacks (that hero would fail
/// the next load with `CoreContentMissing`): the options that would take
/// it in are disabled. `Decline` always stays enabled.
pub(crate) fn settled_run(content: &ContentDb, state: &mut GameState) -> Vec<LoadWarning> {
    let mut warnings = Vec::new();
    let Some(run) = state.run.as_ref() else {
        return warnings;
    };
    let (RunPhase::Finished(_), Some(RunOffer::Invite(kinds)), Some(choice)) =
        (&run.phase, &run.offer, state.pending_choice.as_mut())
    else {
        return warnings;
    };
    for (option, kind) in choice.options.iter_mut().zip(kinds) {
        let (InviteOption::Accept { slot } | InviteOption::Queue { slot }) = kind else {
            continue;
        };
        let Some(member) = run.party.get(usize::from(*slot)) else {
            continue;
        };
        let mut m = Missing {
            content,
            first: None,
        };
        m.hero(&member.hero);
        if let Some(missing) = m.first {
            option.enabled = false;
            let w = LoadWarning::RecruitUnavailable {
                run: run.id,
                missing,
            };
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
    }
    warnings
}

/// A settled run's pending `TalentPick` that offers a talent content
/// lacks would grant it: the offer and its choice are dropped, and the
/// caller asks the pick again (`run::finish::summary_next`).
pub(crate) fn settled_talent_offer(
    content: &ContentDb,
    state: &mut GameState,
) -> Option<LoadWarning> {
    let run = state.run.as_mut()?;
    if !matches!(run.phase, RunPhase::Finished(_)) {
        return None;
    }
    let Some(RunOffer::Talent {
        hero,
        tier,
        talents,
    }) = &run.offer
    else {
        return None;
    };
    let gone = talents.iter().find(|t| !has(content, *t))?;
    let w = LoadWarning::TalentOfferRenewed {
        hero: *hero,
        tier: *tier,
        talent: gone.as_str().to_owned(),
    };
    run.offer = None;
    state.pending_choice = None;
    Some(w)
}

/// An unfinished run's pending `EventDecision` was built from the event's
/// options when it was asked, but `run::events::resolve` answers it from
/// the event's options now, by index. When the labels differ (a content
/// update added, removed or reordered options) the stale choice is
/// dropped, keeping the offer, and the caller asks it again
/// (`run::events::ask_again`). Same labels: left as saved, so a clean
/// save plays on identically. Call only when the run is not abandoned (an
/// event content lacks abandons it, `run_fight`).
pub(crate) fn pending_event(content: &ContentDb, state: &mut GameState) -> Option<LoadWarning> {
    let run = state.run.as_ref()?;
    if matches!(run.phase, RunPhase::Finished(_)) {
        return None;
    }
    let Some(RunOffer::Event { event, .. }) = &run.offer else {
        return None;
    };
    let def = content.by_id(event)?;
    let choice = state.pending_choice.as_ref()?;
    if choice.kind != ChoiceKind::EventDecision {
        return None;
    }
    let saved: Vec<String> = choice.options.iter().map(|o| o.label.clone()).collect();
    let now: Vec<String> = def.options.iter().map(|o| o.label.clone()).collect();
    if saved == now {
        return None;
    }
    let w = LoadWarning::EventOptionsRenewed {
        run: run.id,
        event: event.as_str().to_owned(),
        saved,
        now,
    };
    state.pending_choice = None;
    Some(w)
}

/// An unfinished run's pending `LootRoll` is about the first held item. When
/// reconcile took that item out (content lost its def), the stale choice is
/// dropped and the caller asks for the next held item, or goes on
/// (`run::rolls::ask_again`); the item's quarantine is the warning. A choice
/// still about that item whose answers are not Need, Greed, Pass (a save
/// from before issue #12) is dropped too, with [`LoadWarning::LootRollRenewed`],
/// and the same item is asked again. `true` when it dropped the choice.
pub(crate) fn pending_roll(state: &mut GameState, warnings: &mut Vec<LoadWarning>) -> bool {
    let Some(run) = state.run.as_ref() else {
        return false;
    };
    if matches!(run.phase, RunPhase::Finished(_)) {
        return false;
    }
    let Some(Choice {
        kind: ChoiceKind::LootRoll,
        context,
        options,
        ..
    }) = state.pending_choice.as_ref()
    else {
        return false;
    };
    let held = run.loot_rolls.first().map(|i| i.id);
    let about = match context {
        Some(ChoiceContext::LootRoll { item_instance, .. }) => Some(*item_instance),
        _ => None,
    };
    if about.is_some() && about == held {
        let saved: Vec<String> = options.iter().map(|o| o.label.clone()).collect();
        if saved
            .iter()
            .map(String::as_str)
            .eq(crate::run::rolls::OPTION_LABELS)
        {
            return false;
        }
        warnings.push(LoadWarning::LootRollRenewed { run: run.id, saved });
    }
    state.pending_choice = None;
    true
}

/// Holds `stock` to the content stock rule: an item that clashes with one
/// kept before it comes off, in the order the validator reports them. The
/// warning when anything did. A stock that keeps every item is untouched.
fn trim_stock(content: &ContentDb, run: RunId, stock: &mut Vec<ItemId>) -> Option<LoadWarning> {
    let mut kept: Vec<ItemId> = Vec::with_capacity(stock.len());
    let mut removed = Vec::new();
    for item in stock.drain(..) {
        if idle_content::run::stock_group_clash(content.tables(), &kept, &item).is_some() {
            removed.push(item.as_str().to_owned());
        } else {
            kept.push(item);
        }
    }
    let names = kept.iter().map(|i| i.as_str().to_owned()).collect();
    *stock = kept;
    (!removed.is_empty()).then_some(LoadWarning::VendorStockTrimmed {
        run,
        removed,
        kept: names,
    })
}

/// An unfinished run's open vendor keeps its stock across a content update.
/// When that stock now breaks the stock rule, the clashing items come off and
/// the stale choice is dropped, keeping the offer, and the caller asks it again
/// (`run::events::ask_again`), as [`pending_event`]. A clean stock is left as
/// saved. Call only when the run is not abandoned.
pub(crate) fn open_vendor(content: &ContentDb, state: &mut GameState) -> Option<LoadWarning> {
    let run = state.run.as_mut()?;
    if matches!(run.phase, RunPhase::Finished(_))
        || state.pending_choice.as_ref()?.kind != ChoiceKind::Vendor
    {
        return None;
    }
    let id = run.id;
    let Some(RunOffer::Vendor { stock, .. }) = &mut run.offer else {
        return None;
    };
    let w = trim_stock(content, id, stock)?;
    state.pending_choice = None;
    Some(w)
}

/// The same for the `Vendor` outcomes an unfinished run has queued: nothing is
/// pending for them, so they open with the stock left. Call only when the run
/// is not abandoned.
pub(crate) fn queued_vendors(content: &ContentDb, state: &mut GameState) -> Vec<LoadWarning> {
    let Some(run) = state.run.as_mut() else {
        return Vec::new();
    };
    if matches!(run.phase, RunPhase::Finished(_)) {
        return Vec::new();
    }
    let id = run.id;
    run.outcome_left
        .iter_mut()
        .filter_map(|q| match &mut q.action {
            Outcome::Vendor { stock, .. } => trim_stock(content, id, stock),
            _ => None,
        })
        .collect()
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
    for k in &run.pending_kills {
        m.check(&k.creature);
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
        for a in &member.carried {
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
    // The fight goes back whenever it resolves, so an abandoned run still
    // ends it as a wipe and counts its totals, like `AbandonRun`.
    let fight_gone = match fight {
        Some(f) => match f.intern(content) {
            Ok(mut c) => {
                if m.first.is_none() {
                    live_player_rules(content, run, &mut c);
                }
                run.combat = Some(c);
                None
            }
            Err(id) => Some(id),
        },
        // A fight in progress that the save does not have (hand-edited).
        None if run.phase == RunPhase::InCombat => Some("game.run.combat".to_owned()),
        None => None,
    };
    m.first.or(fight_gone)
}
