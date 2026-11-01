//! Run auras and what the run reads from them: spec 06 §3.6, §3.8, spec 05
//! §4 (`RewardMod`, `EncounterRateMod` "read by run system"). Tags:
//! RUN-011, RUN-014, ABIL-050.
//!
//! A run aura (boon, downside, event curse, the modifier's `on_party`) is
//! an aura like any other: [`add`] puts it on a run's list through the
//! aura engine's holder-agnostic apply (stack rules, `unique_group`), and
//! combat start mirrors the list onto every hero (`encounter::fight`). An
//! `on_party` aura may be `Combat` (spec 05 §7.1): each fight gives it afresh,
//! and combat end takes it off, so [`store`] keeps no state for it.
//!
//! Each member also carries the state its run auras were left in by the
//! last fight (`PartyMember.carried`, spec 04 §3.11 step 2): [`store`]
//! writes it after a won fight, [`carried`] hands it to the next one, and
//! [`add_run`]/[`add_member`] apply a re-taken aura's stack rule to it.

use idle_content::ContentDb;
use idle_content::abilities::{AuraScope, Modifier};
use idle_content::key::AuraKey;
use idle_content::run::ModifierEnemies;

use crate::abilities::auras;
use crate::combat::unit::{AuraInstance, Combat, TriggerState};
use crate::state::{CarriedAura, CarriedInstance, PartyMember, Run, RunAura, Tick};

use super::rewards::BP;

/// Applies `stacks` of `aura` to a run aura list (`[ABIL-050]`): its stack
/// rule against an instance already there, other auras of its
/// `unique_group` taken off. Ids that left the content pack are dropped.
pub(crate) fn add(
    content: &ContentDb,
    list: &mut Vec<RunAura>,
    aura: AuraKey,
    stacks: u8,
    now: Tick,
) {
    let mut instances = Vec::new();
    for a in list.iter() {
        if let Some(k) = content.key(&a.aura) {
            auras::apply_outside(content, &mut instances, k, a.stacks, now);
        }
    }
    auras::apply_outside(content, &mut instances, aura, stacks.max(1), now);
    *list = instances
        .iter()
        .map(|i| RunAura {
            aura: content.get(i.def).id.clone(),
            stacks: i.stacks,
        })
        .collect();
}

/// Keys and stacks of a run aura list, as `setup::start` takes them.
pub(crate) fn keys(content: &ContentDb, list: &[RunAura]) -> Vec<(AuraKey, u8)> {
    list.iter()
        .filter_map(|a| content.key(&a.aura).map(|k| (k, a.stacks)))
        .collect()
}

/// The auras every party unit carries into a fight: the modifier's
/// `on_party` (`[RUN-014]`), then the run's list (boons, `[RUN-011]`).
pub(crate) fn party(content: &ContentDb, run: &Run) -> Vec<(AuraKey, u8)> {
    let modifier = run
        .modifier
        .as_ref()
        .and_then(|m| content.by_id(m))
        .and_then(|m| m.on_party.as_ref())
        .and_then(|a| content.key(a))
        .map(|k| (k, 1));
    modifier
        .into_iter()
        .chain(keys(content, &run.run_auras))
        .collect()
}

/// One member's run auras, the party's then its own, each once (the
/// modifier's `on_party` may also be on the run list).
fn all(content: &ContentDb, run: &Run, m: &PartyMember) -> Vec<(AuraKey, u8)> {
    let mut all: Vec<(AuraKey, u8)> = Vec::new();
    for (k, stacks) in party(content, run)
        .into_iter()
        .chain(keys(content, &m.run_auras))
    {
        if !all.iter().any(|&(a, _)| a == k) {
            all.push((k, stacks));
        }
    }
    all
}

/// One member's run auras as the next fight mirrors them: the party's,
/// then its own, less those a fight took off this member
/// (`CarriedAura.instance` is `None`), put through the stack rules and
/// `unique_group` in that order (`[ABIL-021]`, `[ABIL-022]`, newer wins).
/// So an aura on both lists is one instance (an `add_stack` aura sums
/// both), and a party buff a hero cast in a fight, on its own list since
/// (`store`), keeps a run aura of its group (the Mark boon) off it.
pub(crate) fn member(content: &ContentDb, run: &Run, m: &PartyMember) -> Vec<(AuraKey, u8)> {
    let mut list = Vec::new();
    for (k, stacks) in party(content, run)
        .into_iter()
        .chain(keys(content, &m.run_auras))
    {
        let id = &content.get(k).id;
        let gone = m
            .carried
            .iter()
            .any(|c| &c.aura == id && c.instance.is_none());
        if !gone {
            auras::apply_outside(content, &mut list, k, stacks.max(1), Tick(0));
        }
    }
    list.iter().map(|i| (i.def, i.stacks)).collect()
}

/// The carried state of a member's run auras as instances, for a fight
/// starting at `now` to mirror in place of fresh ones (spec 04 §3.11
/// step 2), thawed to `now` ([`thaw`]). Ids that left the content pack are
/// dropped; a trigger list whose length content changed is fitted to the
/// def.
pub(crate) fn carried(content: &ContentDb, m: &PartyMember, now: Tick) -> Vec<AuraInstance> {
    m.carried
        .iter()
        .filter_map(|c| Some((content.key(&c.aura)?, c.instance.as_ref()?)))
        .map(|(k, c)| instance(content, k, c, now))
        .collect()
}

/// ADR-0029: a run aura's clock stands still out of combat. Its times
/// move on by the ticks from `c.at` (the fight that left it, or the last
/// re-apply between fights) to `now`, so what was 40 ticks from expiring
/// then still is, and a trigger's cooldown or `OnTick` period has as long
/// to go. A pre-format-8 state (`at: None`) is on the game clock already.
fn instance(content: &ContentDb, def: AuraKey, c: &CarriedInstance, now: Tick) -> AuraInstance {
    let mut triggers = c.triggers.clone();
    triggers.resize(content.get(def).triggers.len(), TriggerState::default());
    let mut inst = AuraInstance {
        def,
        source: None,
        stacks: c.stacks,
        applied_at: c.applied_at,
        expires_at: c.expires_at,
        next_tick_at: c.next_tick_at,
        power: c.power,
        absorb_left: c.absorb_left,
        triggers,
    };
    inst.shift(c.at.map_or(0, |at| now.0.saturating_sub(at.0)));
    inst
}

/// An instance's state frozen at `at`.
fn saved(i: &AuraInstance, at: Tick) -> CarriedInstance {
    CarriedInstance {
        at: Some(at),
        stacks: i.stacks,
        applied_at: i.applied_at,
        expires_at: i.expires_at,
        next_tick_at: i.next_tick_at,
        power: i.power,
        absorb_left: i.absorb_left,
        triggers: i.triggers.clone(),
    }
}

/// After a won fight: each member keeps the state its hero unit left its
/// run auras in, frozen at the fight's end (`Combat.ended`, else `now`;
/// ADR-0029) or, for a hero still down (fled, or staying dead), at the tick
/// it went down (`Unit.down_since`, ADR-0034; one raised at the fight's end
/// was thawed then), or `None` for one the fight used up (`Unit.spent`: a drained
/// shield, an expiry). One the fight took off any other way (a dispel,
/// `RemoveAura`, another aura of its `unique_group` such as a druid's Mark
/// over the Mark boon, `[ABIL-022]`) was not used up: it gets no entry,
/// and the next fight applies it fresh unless the aura that replaced it is
/// carried too ([`member`]). One the fight's start did not mirror (gone,
/// or kept off by a newer one of its group) keeps the entry it had, so it
/// comes back when the newer one is taken off. The party's units are the
/// fight's first, in slot order.
///
/// A `Run`-scoped aura cast in the fight that is on none of the member's
/// lists (a party buff, a stance, `[ABIL-023]`, spec 05 §6 "one cast covers
/// the run") joins the member's own list with its state, so the next fight
/// mirrors it and the AI does not recast it. It is the holder's from then
/// on: its source is dropped, and it stays whatever becomes of its caster.
pub(crate) fn store(content: &ContentDb, run: &mut Run, combat: &Combat, now: Tick) {
    for i in 0..run.party.len() {
        let Some(unit) = combat.units.get(i) else {
            continue;
        };
        let at = unit.down_since.or(combat.ended).unwrap_or(now);
        let on: Vec<AuraKey> = all(content, run, &run.party[i])
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        // What this fight's start mirrored onto the unit ([`member`]); an
        // aura left off it (gone, or kept off by another of its group) was
        // not taken off by this fight, so it keeps the entry it had.
        let mirrored: Vec<AuraKey> = member(content, run, &run.party[i])
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        let before = std::mem::take(&mut run.party[i].carried);
        for a in &unit.auras {
            if content.get(a.def).scope == AuraScope::Run && !on.contains(&a.def) {
                add(
                    content,
                    &mut run.party[i].run_auras,
                    a.def,
                    a.stacks,
                    a.applied_at,
                );
            }
        }
        let list = all(content, run, &run.party[i])
            .into_iter()
            .filter_map(|(k, _)| {
                let id = &content.get(k).id;
                if let Some(a) = unit.auras.iter().find(|a| a.def == k) {
                    return Some(CarriedAura {
                        aura: id.clone(),
                        instance: Some(saved(a, at)),
                    });
                }
                if !mirrored.contains(&k) {
                    return before.iter().find(|c| &c.aura == id).cloned();
                }
                unit.spent.contains(&k).then(|| CarriedAura {
                    aura: id.clone(),
                    instance: None,
                })
            })
            .collect();
        run.party[i].carried = list;
    }
}

/// [`add`] for the run's own list (every member), then the stack rule on
/// each member's carried state. The new aura is newer than what a member's
/// own list holds of its `unique_group` (a Mark a druid cast, then the Mark
/// boon): that entry leaves the member's list (`[ABIL-022]`).
pub(crate) fn add_run(content: &ContentDb, run: &mut Run, aura: AuraKey, stacks: u8, now: Tick) {
    add(content, &mut run.run_auras, aura, stacks, now);
    if let Some(group) = &content.get(aura).unique_group {
        let id = &content.get(aura).id;
        for m in &mut run.party {
            m.run_auras.retain(|a| {
                &a.aura == id
                    || content
                        .by_id(&a.aura)
                        .is_none_or(|d| d.unique_group.as_ref() != Some(group))
            });
        }
    }
    for i in 0..run.party.len() {
        reapply(content, run, i, aura, stacks, now);
    }
}

/// [`add`] for one member's own list, then its carried state.
pub(crate) fn add_member(
    content: &ContentDb,
    run: &mut Run,
    slot: usize,
    aura: AuraKey,
    stacks: u8,
    now: Tick,
) {
    let Some(m) = run.party.get_mut(slot) else {
        return;
    };
    add(content, &mut m.run_auras, aura, stacks, now);
    reapply(content, run, slot, aura, stacks, now);
}

/// An aura applied again between fights acts on what a member carries
/// (`[ABIL-021]`): a live instance follows its stack rule (a refresh
/// refills a shield and resets the duration from now, and the carried times
/// are frozen at now again; its power snapshot stays); one a fight used up
/// starts fresh next fight. Carried auras no longer on the
/// member's lists (another of a `unique_group` replaced them) are dropped.
fn reapply(content: &ContentDb, run: &mut Run, slot: usize, aura: AuraKey, stacks: u8, now: Tick) {
    let on: Vec<AuraKey> = all(content, run, &run.party[slot])
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    let m = &mut run.party[slot];
    m.carried
        .retain(|c| content.key(&c.aura).is_some_and(|k| on.contains(&k)));
    let id = &content.get(aura).id;
    let Some(pos) = m.carried.iter().position(|c| &c.aura == id) else {
        return;
    };
    let Some(c) = &m.carried[pos].instance else {
        m.carried.remove(pos);
        return;
    };
    // Thawed to now, changed, and frozen again at now (ADR-0029).
    let mut list = vec![instance(content, aura, c, now)];
    auras::apply_outside(content, &mut list, aura, stacks.max(1), now);
    let power = c.power;
    m.carried[pos].instance = list.first().map(|i| CarriedInstance {
        power,
        ..saved(i, now)
    });
}

/// The run modifier's `on_enemies` aura, one stack, with the creatures it
/// goes on (`[RUN-014]`). A `final_boss` modifier gives it only to the
/// fight at the dungeon's clear node (`at_clear_node`).
pub(crate) fn enemies(
    content: &ContentDb,
    run: &Run,
    at_clear_node: bool,
) -> Vec<(AuraKey, u8, ModifierEnemies)> {
    run.modifier
        .as_ref()
        .and_then(|m| content.by_id(m))
        .filter(|m| m.enemies != ModifierEnemies::FinalBoss || at_clear_node)
        .and_then(|m| {
            m.on_enemies
                .as_ref()
                .and_then(|a| content.key(a))
                .map(|k| (k, 1, m.enemies))
        })
        .into_iter()
        .collect()
}

/// The run's reward multipliers, in bp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mults {
    /// XP: the modifier's `reward_mult_bp` with the party's `RewardMod.xp_bp`.
    pub xp_bp: u32,
    /// Loot chance factor on top of the pack's `loot_mult_bp`
    /// (`RewardMod.loot_bp`).
    pub loot_bp: u32,
    /// Coin: `reward_mult_bp` with `RewardMod.gold_bp`.
    pub coin_bp: u32,
}

/// `factor_bp × (10 000 + add_bp) / 10 000`, never below 0.
fn scale(factor_bp: u32, add_bp: i64) -> u32 {
    let f = (i64::from(BP) + add_bp).max(0);
    u32::try_from(i64::from(factor_bp) * f / i64::from(BP)).unwrap_or(u32::MAX)
}

/// The sum of `f` over the party's run auras' modifiers, times stacks.
fn sum(content: &ContentDb, run: &Run, f: impl Fn(&Modifier) -> i32) -> i64 {
    let mut total = 0i64;
    for (k, stacks) in party(content, run) {
        for m in &content.get(k).modifiers {
            total += i64::from(f(m)) * i64::from(stacks.max(1));
        }
    }
    total
}

/// The run's reward multipliers: the modifier's `reward_mult_bp` on XP and
/// coin (`[RUN-014]`), and the `RewardMod`s of the party's run auras (a
/// boon such as Sayge's Fortune) added to it, stacks counted.
pub(crate) fn rewards(content: &ContentDb, run: &Run) -> Mults {
    let reward = run
        .modifier
        .as_ref()
        .and_then(|m| content.by_id(m))
        .map_or(BP, |m| m.reward_mult_bp);
    let pick = |which: fn(i32, i32, i32) -> i32| {
        sum(content, run, |m| match *m {
            Modifier::RewardMod {
                xp_bp,
                loot_bp,
                gold_bp,
            } => which(xp_bp, loot_bp, gold_bp),
            _ => 0,
        })
    };
    Mults {
        xp_bp: scale(reward, pick(|x, _, _| x)),
        loot_bp: scale(BP, pick(|_, l, _| l)),
        coin_bp: scale(reward, pick(|_, _, g| g)),
    }
}

/// The encounter chance factor of the party's `EncounterRateMod`s, in bp
/// (10 000 = unchanged, never below 0).
pub(crate) fn encounter_rate_bp(content: &ContentDb, run: &Run) -> u32 {
    scale(
        BP,
        sum(content, run, |m| match *m {
            Modifier::EncounterRateMod { bp } => bp,
            _ => 0,
        }),
    )
}
