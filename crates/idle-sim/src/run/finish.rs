//! Run end: the clear (spec 06 §3.4 `clear_at_node`), the outcomes and
//! their settlement (§3.9, ADR-0004, ADR-0021), `AbandonRun` and
//! `AcknowledgeSummary`. Tags: RUN-015, RUN-016, RUN-017, RUN-019,
//! RUN-020, PROG-051, PROG-061, GUILD-005, GUILD-006, GUILD-030.
//!
//! [`clear`] pays the clear chest and `clear_xp` when the run passes its
//! clear node. [`settle`] runs once as the run enters `Finished`: the loot
//! bag and coin to the guild, guild XP, the streak, the `RunRecord`, then
//! `RunFinished`, then the summary's questions ([`summary_next`]): run-end
//! `TalentPick` choices (spec 08 §3.3), then the invite on a clear (spec
//! 07 §3.6).

use idle_content::ContentDb;
use idle_content::run::{DungeonDef, Node};

use crate::Ctx;
use crate::abilities::EffectCtx;
use crate::combat::death;
use crate::combat::unit::{Combat, FightResult, Team};
use crate::events::{EventBuffer, EventKind, LootSource};
use crate::guild::roster;
use crate::progression;
use crate::run::{self, modifiers, rewards};
use crate::state::{
    ClearRecord, FightSite, Guild, HeroId, HeroStats, ItemInstance, PartyMember, PartyMemberRecord,
    Progress, Run, RunOutcome, RunPhase, RunRecord, Tick, WipeSite,
};

/// Basis points for 100%.
const BP: u64 = 10_000;

/// The segment whose node counts as the clear (spec 06 §3.4):
/// `clear_at_node`, else the last `Boss` node. `None` for a dungeon with
/// no boss: reaching `Exit` is the clear.
pub(crate) fn clear_index(def: &DungeonDef) -> Option<u16> {
    def.clear_at_node.or_else(|| {
        def.segments
            .iter()
            .rposition(|s| matches!(s.node, Some(Node::Boss(_))))
            .and_then(|i| u16::try_from(i).ok())
    })
}

/// The run passes its clear node (once): `DungeonCleared`, the clear in
/// `GameState.progress` ([`record_clear`], `ModifierUnlocked` on a first
/// clear, then `DungeonUnlocked` for each dungeon it opened), then each
/// member's `clear_xp` (gray rule against the dungeon's max level, the
/// run's XP multiplier), then the clear chest into the loot bag and its
/// coin (`[RUN-016]`, `[PROG-051]`), in the reward phase's order
/// (`[RUN-008]`). `RewardMod`s count like on any other drop.
pub(crate) fn clear(ctx: &mut Ctx<'_>) {
    let content = ctx.content;
    let now = ctx.state.tick;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    if run.cleared {
        return;
    }
    run.cleared = true;
    let Some(def) = content.by_id(&run.dungeon) else {
        return;
    };
    ctx.events.emit(
        now,
        EventKind::DungeonCleared {
            dungeon: def.id.as_str().to_owned(),
        },
    );
    let was_locked = ctx
        .state
        .guild
        .as_ref()
        .map(|g| run::locked(content, g, &ctx.state.progress));
    record_clear(
        &mut ctx.state.progress,
        ctx.events,
        def,
        now,
        now.since(run.started_tick),
    );
    if let (Some(guild), Some(was_locked)) = (ctx.state.guild.as_ref(), was_locked) {
        run::emit_unlocked(
            content,
            guild,
            &ctx.state.progress,
            &was_locked,
            ctx.events,
            now,
        );
    }
    let m = modifiers::rewards(content, run);
    let t = &content.tuning().progression;
    for (slot, member) in run.party.iter_mut().enumerate() {
        let slot = u8::try_from(slot).expect("party of 5");
        let xp = progression::clear_xp(
            t,
            member.hero.level,
            def.level_range[1],
            def.clear_xp,
            m.xp_bp,
        );
        progression::award(
            ctx.events,
            now,
            content,
            &mut ctx.state.rng,
            slot,
            member,
            xp,
        );
        progression::talents::assign_random_defaults(content, member);
    }
    if let Some(key) = content.key(&def.clear_loot) {
        let from = LootSource::Chest {
            table: def.clear_loot.as_str().to_owned(),
        };
        let coin = rewards::drop_table(ctx, key, m.loot_bp, m.coin_bp, &from);
        rewards::gold(ctx, coin);
    }
}

/// Records a clear of `def` in `progress` (spec 06 §3.4 "recorded on
/// passing that node", spec 08 §3.9): the count, the fastest clear (start
/// to clear node), the first clear's tick; on the first clear, each
/// `unlocks_modifiers` entry not yet unlocked is added with one
/// `ModifierUnlocked` (`[PROG-061]`), in content order.
pub(crate) fn record_clear(
    progress: &mut Progress,
    events: &mut EventBuffer,
    def: &DungeonDef,
    now: Tick,
    ticks: u64,
) {
    if let Some(r) = progress.cleared.get_mut(&def.id) {
        r.count = r.count.saturating_add(1);
        r.best_ticks = r.best_ticks.min(ticks);
        return;
    }
    progress.cleared.insert(
        def.id.clone(),
        ClearRecord {
            count: 1,
            best_ticks: ticks,
            first_tick: now,
        },
    );
    for m in &def.unlocks_modifiers {
        if progress.unlocked_modifiers.insert(m.clone()) {
            events.emit(
                now,
                EventKind::ModifierUnlocked {
                    modifier: m.as_str().to_owned(),
                },
            );
        }
    }
}

/// Adds a fight's party totals to each member's run totals.
pub(crate) fn tally(party: &mut [PartyMember], combat: &Combat) {
    let heroes = combat.units.iter().filter(|u| u.team == Team::Party);
    for (member, unit) in party.iter_mut().zip(heroes) {
        let t = &mut member.totals;
        t.damage = t.damage.saturating_add(unit.totals.damage);
        t.healing = t.healing.saturating_add(unit.totals.healing);
        t.taken = t.taken.saturating_add(unit.totals.taken);
        t.deaths = t.deaths.saturating_add(unit.totals.deaths);
    }
}

/// Where the fight in progress wipes (spec 06 §4.1): the run's
/// [`Run::site`], else (a fight built outside the walk) its pack by the
/// fight's kind.
pub(crate) fn wipe_site(content: &ContentDb, run: &Run) -> Option<WipeSite> {
    if run.site.is_some() {
        return run.site.clone();
    }
    let combat = run.combat.as_ref()?;
    let pack = content.get(combat.pack?).id.clone();
    match combat.site {
        FightSite::Boss => Some(WipeSite::Boss { pack }),
        FightSite::Random | FightSite::Event => Some(WipeSite::Random { pack }),
        // No enemy, no wipe site: an abandon settles `Abandoned` (`[RUN-024]`).
        FightSite::Prepare => None,
    }
}

/// `AbandonRun` (`[RUN-019]`): a fight in progress ends at once as a wipe
/// (`CombatEnded`, end-of-combat triggers), a pending run choice is
/// dropped, and the run settles as `Abandoned`, which pays like a wipe
/// (ADR-0004).
pub(crate) fn abandon(ctx: &mut Ctx<'_>) {
    let state = &mut *ctx.state;
    let Some(run) = state.run.as_mut() else {
        return;
    };
    if let Some(combat) = run.combat.as_mut()
        && combat.result.is_none()
    {
        let mut ectx = EffectCtx {
            content: ctx.content,
            combat,
            rng: &mut state.rng,
            events: ctx.events,
            now: state.tick,
        };
        // An unsupported effect in an end trigger ends only that step.
        let _ = death::finish(&mut ectx, FightResult::Wipe);
    }
    settle(ctx, RunOutcome::Abandoned);
}

/// `AcknowledgeSummary` (`[RUN-017]`; the command matrix refuses it while
/// a choice is pending): the run is gone, randoms with it.
pub(crate) fn acknowledge(ctx: &mut Ctx<'_>) {
    ctx.state.run = None;
}

/// The run ends with `outcome` (spec 06 §3.9): the kills of a boss
/// sequence's packs won before a wipe or abandon are paid first
/// ([`super::rewards::pay`]); whatever else was still in flight is
/// dropped (offer, queued outcome, bonus loot, sequence, a
/// pending run choice), the last fight's totals counted; then, in order,
/// coin to the guild (always, `[RUN-015]`, `[PROG-051]`), guild XP (`clear_guild_xp` if the run passed its clear,
/// else `wipe_guild_xp`, × the modifier's `reward_mult_bp`,
/// `[GUILD-006]`), the streak (+1 on a clear, else 0), the `RunRecord`
/// (`[RUN-020]`, `[GUILD-030]`), each guild member's level, XP and
/// talents written back to its roster hero with the run added to its
/// lifetime stats, the loot bag assigned (`[PROG-059]`) and handed to each
/// item's bound hero (`[PROG-058]`; an item with no roster hero to hold it
/// leaves with the randoms, never the bank), auto-equip from each hero's inventory
/// when `Settings.auto_equip` is on (spec 08 §3.6, `[PROG-041]`), and
/// `RunFinished`; then [`summary_next`] asks the
/// run-end `TalentPick`s and, on a `Cleared` run, the `Invite` (spec 07
/// §3.6, `[GUILD-021]`). No guild (a test harness)
/// skips the guild's part.
pub(crate) fn settle(ctx: &mut Ctx<'_>, outcome: RunOutcome) {
    // A boss sequence's packs already won keep their rewards (ADR-0019).
    // Every pending kill is an earlier pack's: the fight in progress (the
    // wiped one, or a won one abandoned in `Rewarding`) never added its own.
    super::rewards::pay(ctx, 0);
    let content = ctx.content;
    let now = ctx.state.tick;
    let auto_equip = ctx.state.settings.auto_equip;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    run.offer = None;
    run.outcome_left.clear();
    run.pending_bonus_loot = None;
    run.sequence_left.clear();
    run.at_node = false;
    if let Some(combat) = run.combat.take() {
        tally(&mut run.party, &combat);
    }
    run.phase = RunPhase::Finished(outcome.clone());
    // Only a run choice can be pending during a run (hub choices wait in
    // the hub); it goes with the run.
    ctx.state.pending_choice = None;

    // Held boss items not yet rolled for are kept (`[PROG-056]`).
    super::rolls::release(run);
    let mut items = std::mem::take(&mut run.loot_bag);
    // Every item no one won by a roll goes to a guild hero by the quiet
    // roll, in bag order (`[PROG-059]`); a guild win is already bound.
    // An ability book is bound to no one (`[PROG-072]`): it is not assigned.
    for item in items
        .iter_mut()
        .filter(|i| i.bound_to.is_none() && !is_book(content, i))
    {
        if let Some((hero, rolls)) =
            super::rolls::assign(content, &run.party, &mut ctx.state.rng, item)
        {
            ctx.events.emit(
                now,
                EventKind::LootAssigned {
                    item_instance: item.id,
                    item: item.def.as_str().to_owned(),
                    hero,
                    rolls,
                },
            );
        }
    }
    let coin = std::mem::take(&mut run.gold_copper);
    let def = content.by_id(&run.dungeon);
    let base_xp = def.map_or(0, |d| {
        if run.cleared {
            d.clear_guild_xp
        } else {
            d.wipe_guild_xp
        }
    });
    let reward_bp = run
        .modifier
        .as_ref()
        .and_then(|m| content.by_id(m))
        .map_or(10_000, |m| m.reward_mult_bp);
    let guild_xp = u64::from(base_xp).saturating_mul(u64::from(reward_bp)) / BP;
    let record = RunRecord {
        run: run.id,
        dungeon: run.dungeon.clone(),
        outcome: outcome.clone(),
        cleared: run.cleared,
        duration_ticks: now.since(run.started_tick),
        party: run
            .party
            .iter()
            .enumerate()
            .map(|(slot, m)| PartyMemberRecord {
                slot: u8::try_from(slot).unwrap_or(u8::MAX),
                hero: m.guild_hero(),
                spec: m.hero.spec.clone(),
                level: m.hero.level,
                totals: m.totals,
            })
            .collect(),
        kills: run.kills,
        fights: run.fights,
        loot_count: u16::try_from(items.len()).unwrap_or(u16::MAX),
        gold_copper: coin,
        guild_xp: if ctx.state.guild.is_some() {
            guild_xp
        } else {
            0
        },
        boons: run.boons_taken.iter().map(|b| b.boon.clone()).collect(),
        modifier: run.modifier.clone(),
        recruited: None,
        finished_tick: now,
    };

    if let Some(guild) = ctx.state.guild.as_mut() {
        // A guild member's progression goes back to its roster hero (spec
        // 02 §4.4), and the run adds to its lifetime stats (spec 07 §3.9).
        for m in &run.party {
            if let Some(h) = m.guild_hero().and_then(|id| guild.heroes.get_mut(&id)) {
                h.level = m.hero.level;
                h.xp = m.hero.xp;
                h.talents.clone_from(&m.hero.talents);
                h.pending_talent_tiers
                    .clone_from(&m.hero.pending_talent_tiers);
                // Abilities learned on the run's level-ups (`[PROG-071]`).
                h.abilities.clone_from(&m.hero.abilities);
                add_lifetime(&mut h.lifetime, m, &outcome, run.kills);
            }
        }
        // Bind on Pickup: each item lands in its bound hero's inventory
        // (`[PROG-058]`). An item with no roster hero to hold it (the run
        // had no guild hero, or its hero left the roster) leaves with the
        // randoms, like a random's roll win (`[PROG-055]`): run loot never
        // enters the guild bank (issue #63).
        for item in items {
            // The one exception to "run loot never enters the bank": an
            // ability book goes there unbound, stacking, whatever party the
            // run had (`[PROG-072]`, spec 08 §3.7).
            if is_book(content, &item) {
                bank_book(content, &mut guild.bank, item);
                continue;
            }
            let holder = item
                .bound_to
                .filter(|h| guild.roster.contains(h))
                .and_then(|h| guild.heroes.get_mut(&h));
            if let Some(h) = holder {
                stack_copy(&mut h.inventory, item);
            }
        }
        guild.gold_copper = guild.gold_copper.saturating_add(coin);
        award_guild_xp(
            content,
            ctx.events,
            now,
            guild,
            &ctx.state.progress,
            guild_xp,
        );
        let streak = guild.streaks.entry(record.dungeon.clone()).or_insert(0);
        *streak = if record.cleared {
            streak.saturating_add(1)
        } else {
            0
        };
        let totals = &mut guild.totals;
        totals.runs = totals.runs.saturating_add(1);
        match outcome {
            RunOutcome::Cleared => totals.clears = totals.clears.saturating_add(1),
            RunOutcome::Wiped { .. } => totals.wipes = totals.wipes.saturating_add(1),
            RunOutcome::Abandoned => totals.abandons = totals.abandons.saturating_add(1),
        }
        totals.kills = totals.kills.saturating_add(u64::from(record.kills));
        totals.gold_copper = totals.gold_copper.saturating_add(coin);
        guild.history.push(record.clone());
        let cap = usize::from(content.tuning().guild.history_max);
        if guild.history.len() > cap {
            let excess = guild.history.len() - cap;
            guild.history.drain(..excess);
        }
        if auto_equip {
            // Spec 08 §3.6: the run's guild members in slot order, then
            // the rest of the roster in roster order (`[PROG-041]`).
            let mut order: Vec<HeroId> = run.party.iter().filter_map(|m| m.guild_hero()).collect();
            for &id in &guild.roster {
                if !order.contains(&id) {
                    order.push(id);
                }
            }
            order.retain(|id| guild.roster.contains(id));
            crate::loot::equip::auto_equip(
                content,
                guild,
                &order,
                &mut ctx.state.ids,
                ctx.events,
                now,
            );
        }
    }
    ctx.events.emit(
        now,
        EventKind::RunFinished {
            outcome,
            summary: record,
        },
    );
    summary_next(ctx);
}

/// Whether `item` is an ability book (its def has `ability_book`).
fn is_book(content: &ContentDb, item: &ItemInstance) -> bool {
    content
        .by_id(&item.def)
        .is_some_and(|d| d.ability_book.is_some())
}

/// Puts a run item into its bound hero's bags (`[PROG-076]`, spec 08
/// §3.7): onto the first stack there of the same def, bound to the same
/// hero, unranked (`merged` 0) and not quarantined, whatever the def's
/// `max_stack` (equipment's is 1; these copies only wait for a merge), the
/// incoming id leaving the state; else as its own instance.
fn stack_copy(inventory: &mut Vec<ItemInstance>, item: ItemInstance) {
    let stack = inventory.iter_mut().find(|s| {
        s.def == item.def && s.bound_to == item.bound_to && s.merged == 0 && !s.quarantined
    });
    match stack {
        Some(s) => s.count = s.count.saturating_add(item.count),
        None => inventory.push(item),
    }
}

/// Puts a book into the guild bank: onto the first unbound stack of the
/// same item with room (`max_stack`), any overflow as a new instance.
fn bank_book(content: &ContentDb, bank: &mut crate::state::Inventory, mut item: ItemInstance) {
    let max = content.by_id(&item.def).map_or(1, |d| d.max_stack);
    for stack in bank
        .items
        .iter_mut()
        .filter(|s| s.def == item.def && s.bound_to.is_none() && !s.quarantined)
    {
        let room = max.saturating_sub(stack.count).min(item.count);
        stack.count += room;
        item.count -= room;
        if item.count == 0 {
            return;
        }
    }
    item.bound_to = None;
    bank.items.push(item);
}

/// The summary's next question (spec 06 §3.4, spec 07 §3.6): each run-end
/// `TalentPick` in turn (`[PROG-012]`), then, for a `Cleared` run of a
/// guild, the `Invite`. Called once by [`settle`] and again by each
/// `TalentPick` resolution.
pub(crate) fn summary_next(ctx: &mut Ctx<'_>) {
    if progression::talents::offer_next(ctx) {
        return;
    }
    let cleared = ctx.state.guild.is_some()
        && ctx
            .state
            .run
            .as_ref()
            .is_some_and(|r| r.phase == RunPhase::Finished(RunOutcome::Cleared));
    if cleared {
        crate::guild::invite::offer(ctx);
    }
}

/// Adds guild XP (`GuildXpGained`) and raises the level to the largest
/// index of `guild_xp_curve` at or below the total (`[GUILD-005]`), one
/// `GuildLevelUp` per level, each followed by `DungeonUnlocked` for the
/// dungeons whose `unlock_min_guild_level` it reached (`[PROG-060]`).
fn award_guild_xp(
    content: &ContentDb,
    events: &mut crate::events::EventBuffer,
    now: crate::state::Tick,
    guild: &mut Guild,
    progress: &Progress,
    amount: u64,
) {
    if amount == 0 {
        return;
    }
    guild.xp = guild.xp.saturating_add(amount);
    events.emit(
        now,
        EventKind::GuildXpGained {
            amount,
            xp: guild.xp,
        },
    );
    let t = &content.tuning().guild;
    let level = roster::level_for(t, guild.xp);
    while guild.level < level {
        let was_locked = run::locked(content, guild, progress);
        guild.level += 1;
        let roster_cap = guild.roster_cap(t);
        events.emit(
            now,
            EventKind::GuildLevelUp {
                level: guild.level,
                roster_cap,
            },
        );
        run::emit_unlocked(content, guild, progress, &was_locked, events, now);
    }
}

/// One run added to a guild member's lifetime stats (spec 07 §3.9): a run,
/// a clear when the outcome is `Cleared` (as `GuildTotals.clears`), the
/// run's kills (the party's, each member's share is the whole), and the
/// member's sums over the run's fights.
pub(crate) fn add_lifetime(l: &mut HeroStats, m: &PartyMember, outcome: &RunOutcome, kills: u32) {
    l.runs = l.runs.saturating_add(1);
    if *outcome == RunOutcome::Cleared {
        l.clears = l.clears.saturating_add(1);
    }
    l.kills = l.kills.saturating_add(u64::from(kills));
    l.deaths = l.deaths.saturating_add(m.totals.deaths);
    l.damage_done = l.damage_done.saturating_add(m.totals.damage);
    l.healing_done = l.healing_done.saturating_add(m.totals.healing);
    l.damage_taken = l.damage_taken.saturating_add(m.totals.taken);
}
