//! The reward step after a won fight, and loot that lands in the bag:
//! spec 06 §3.4–§3.5, spec 08 §3.1, §3.7. Tags: RUN-008, RUN-014,
//! PROG-001, PROG-050.

use idle_content::key::LootTableKey;
use idle_content::run::Classification;

use crate::Ctx;
use crate::combat::unit::{Combat, Team, UnitSource, UnitState};
use crate::events::{EventKind, LootSource};
use crate::loot;
use crate::progression;
use crate::run::encounter;
use crate::state::{ItemInstance, PartyMember, Run, RunPhase, Vitals};

/// Basis points for 100%.
pub(crate) const BP: u32 = 10_000;

/// 3c, after a won fight (`[RUN-008]`): XP, then loot, then coin for the
/// creatures killed; each hero's HP and resource are carried to the next
/// fight (spec 04 §3.9); then the next pack of a boss sequence starts (each
/// pack is rewarded as it falls, spec 06 §3.4), or the node the fight
/// belonged to is done, or the walk goes on. The boon offer or event
/// (1.5.3) goes before the walk resumes.
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let Some(combat) = ctx.state.run.as_mut().and_then(|r| r.combat.take()) else {
        resume(ctx);
        return;
    };
    award(ctx, &combat);
    if let Some(run) = ctx.state.run.as_mut() {
        carry(&mut run.party, &combat);
    }
    resume(ctx);
}

fn resume(ctx: &mut Ctx<'_>) {
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    if !run.sequence_left.is_empty() {
        let pack = run.sequence_left.remove(0);
        let pack = ctx.content.key(&pack).expect("validated: boss pack");
        encounter::fight(ctx, pack, encounter::Kind::Boss);
        return;
    }
    run.phase = RunPhase::Walking;
    if std::mem::take(&mut run.at_node) {
        super::nodes::leave(ctx);
    }
}

/// The run's reward multiplier: its modifier's `reward_mult_bp`, applied to
/// XP and coin (`[RUN-014]`).
pub(crate) fn reward_mult_bp(content: &idle_content::ContentDb, run: &Run) -> u32 {
    run.modifier
        .as_ref()
        .and_then(|m| content.by_id(m))
        .map_or(BP, |m| m.reward_mult_bp)
}

/// XP, loot and coin for the creatures `combat` killed (`Dead`; a fled or
/// never-activated creature was not killed, ADR-0017). Nothing when no
/// creature died. Every party member gets the XP of every kill at its own
/// level before the award (`[PROG-001]`), one award per fight.
fn award(ctx: &mut Ctx<'_>, combat: &Combat) {
    let content = ctx.content;
    let kills: Vec<_> = combat
        .units
        .iter()
        .filter(|u| u.team == Team::Enemy && u.state == UnitState::Dead)
        .filter_map(|u| match u.source {
            UnitSource::Creature { creature, .. } => Some((u.id, creature, u.level)),
            UnitSource::Hero { .. } => None,
        })
        .collect();
    if kills.is_empty() {
        return;
    }
    let (xp_mult, loot_mult) = combat
        .pack
        .map(|p| content.get(p))
        .map_or((BP, BP), |p| (p.xp_mult_bp, p.loot_mult_bp));
    let now = ctx.state.tick;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let reward = reward_mult_bp(content, run);
    run.kills = run
        .kills
        .saturating_add(u32::try_from(kills.len()).unwrap_or(u32::MAX));
    let t = &content.tuning().progression;
    for (slot, m) in run.party.iter_mut().enumerate() {
        let amount = kills
            .iter()
            .map(|&(_, creature, level)| {
                let class: Classification = content.get(creature).classification;
                progression::kill_xp(t, m.level, level, class, xp_mult, reward)
            })
            .sum();
        let slot = u8::try_from(slot).expect("party of 5");
        progression::award(ctx.events, now, t, slot, m, amount);
    }
    let mut coin = 0u64;
    for &(unit, creature, _) in &kills {
        let def = content.get(creature);
        let Some(table) = def.loot.as_ref().and_then(|l| content.key(l)) else {
            continue;
        };
        let from = LootSource::Kill {
            unit,
            creature: def.id.as_str().to_owned(),
        };
        coin += drop_table(ctx, table, loot_mult, reward, &from);
    }
    gold(ctx, coin);
}

/// Rolls `table` into the run's loot bag (one `ItemInstance` and one
/// `LootDropped` per drop) and returns its coin; the caller adds the coin
/// with [`gold`]. Used for kills and chests.
pub(crate) fn drop_table(
    ctx: &mut Ctx<'_>,
    table: LootTableKey,
    loot_mult_bp: u32,
    coin_mult_bp: u32,
    from: &LootSource,
) -> u64 {
    let content = ctx.content;
    let state = &mut *ctx.state;
    let now = state.tick;
    let drops = loot::roll(content, &mut state.rng, table, loot_mult_bp);
    let coin = loot::coin(content, &mut state.rng, table, coin_mult_bp);
    let Some(run) = state.run.as_mut() else {
        return 0;
    };
    for d in drops {
        let id = state.ids.item();
        let def = content.get(d.item).id.clone();
        ctx.events.emit(
            now,
            EventKind::LootDropped {
                item_instance: id,
                item: def.as_str().to_owned(),
                count: d.count,
                from: from.clone(),
            },
        );
        run.loot_bag.push(ItemInstance {
            id,
            def,
            count: d.count,
            obtained: (run.id, now),
            bound_to: None,
        });
    }
    coin
}

/// Adds `coin` to the run's tally with one `GoldGained` (none for 0).
pub(crate) fn gold(ctx: &mut Ctx<'_>, coin: u64) {
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    if coin == 0 {
        return;
    }
    run.gold_copper = run.gold_copper.saturating_add(coin);
    ctx.events
        .emit(ctx.state.tick, EventKind::GoldGained { amount: coin });
}

/// What a won fight leaves each hero with. A fled hero comes back as a
/// survivor at its current HP; a dead one stays dead (only a `NoResurrect`
/// hero, or between the packs of a boss sequence).
fn carry(party: &mut [PartyMember], combat: &Combat) {
    for (member, unit) in party.iter_mut().zip(&combat.units) {
        member.vitals = Some(Vitals {
            hp: unit.hp,
            hp_max: unit.hp_max(),
            resource: unit.resource,
            dead: unit.state == UnitState::Dead,
        });
    }
}
