//! The reward step after a won fight, and loot that lands in the bag:
//! spec 06 §3.4–§3.5, spec 08 §3.1, §3.7. Tags: RUN-008, RUN-014,
//! PROG-001, PROG-050, PROG-062, PROG-072.

use idle_content::ContentDb;
use idle_content::key::{CreatureKey, LootTableKey};
use idle_content::run::{Classification, OutcomeScope};

use crate::Ctx;
use crate::combat::unit::{Combat, Team, UnitSource, UnitState};
use crate::events::{EventKind, LootSource};
use crate::loot;
use crate::progression::{self, XpKill};
use crate::rng::Stream;
use crate::run::{boons, encounter, events, finish, modifiers, rolls};
use crate::state::{FightSite, ItemInstance, PartyMember, PendingKill, Vitals};

/// Basis points for 100%.
pub(crate) const BP: u32 = 10_000;

/// 3c, after a won fight (`[RUN-008]`): XP, then loot, then coin for the
/// creatures killed, then an event fight's `bonus_loot`; each hero's HP and
/// resource are carried to the next fight (spec 04 §3.9). A boss sequence
/// keeps each pack's kills and starts its next pack; the kills of every
/// pack are paid in one reward phase after the last one (spec 06 §3.4,
/// ADR-0019), so the heroes fight every pack at their pre-sequence level.
/// After a boss, its wearable drops are held and rolled for first, one
/// `LootRoll` each (step 2b, `run::rolls`). Then the offer step (spec 06 §3.5 step 3): a boon slate
/// after a boss (`[RUN-010]`) or on a `boon` roll below
/// `offer_chance_bp`, else an event from the dungeon's table on an `event`
/// roll below `event_after_fight_chance_bp`. Then the run goes on
/// (`run::proceed`), at once or when the choice is answered.
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let Some(combat) = ctx.state.run.as_mut().and_then(|r| r.combat.take()) else {
        super::proceed(ctx);
        return;
    };
    if combat.site == FightSite::Prepare {
        prepared(ctx, &combat);
        return;
    }
    let kills = kills_of(ctx.content, &combat);
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    run.kills = run
        .kills
        .saturating_add(u32::try_from(kills.len()).unwrap_or(u32::MAX));
    let won = kills.len();
    run.pending_kills.extend(kills);
    // Before the loot: a consumable in it acts on what this stores
    // (ADR-0036, `modifiers::add_run`).
    modifiers::store(ctx.content, run, &combat, ctx.state.tick);
    let boss = combat.site == FightSite::Boss;
    if run.sequence_left.is_empty() {
        let from = run.loot_bag.len();
        pay(ctx, won);
        if boss {
            // Step 2b: this phase's wearable drops are rolled for
            // (`[PROG-053]`); an event's `bonus_loot` is not.
            rolls::hold(ctx, from);
        }
    }
    bonus(ctx);
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    carry(&mut run.party, &combat);
    finish::tally(&mut run.party, &combat);
    if !run.sequence_left.is_empty() {
        let pack = run.sequence_left.remove(0);
        let pack = ctx.content.key(&pack).expect("validated: boss pack");
        encounter::fight(ctx, pack, encounter::Kind::BossNext);
        return;
    }
    if boss && rolls::ask_next(ctx) {
        // `rolls::resolve` goes on to the offer step after the last roll.
        return;
    }
    if offer_step(ctx, boss) {
        return;
    }
    super::proceed(ctx);
}

/// After a run's preparation fight (spec 06 §3.11, `[RUN-024]`): its run
/// buffs are kept and HP and resource carried as after any won fight, and
/// nothing is paid (no kills, XP, loot, coin, offer or event roll). Then the
/// dungeon's entrance event (`[RUN-026]`), whose answer goes on through
/// `run::proceed`; with none, the run walks.
fn prepared(ctx: &mut Ctx<'_>, combat: &Combat) {
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    modifiers::store(ctx.content, run, combat, ctx.state.tick);
    carry(&mut run.party, combat);
    if let Some(event) = events::draw_prelude(ctx) {
        events::trigger(ctx, event, None);
        if ctx.state.pending_choice.is_some() {
            return;
        }
    }
    super::proceed(ctx);
}

/// Spec 06 §3.5 step 3; `true` if a choice is now pending. The boon roll
/// is skipped after a boss (the offer is certain), the event roll when a
/// slate was drawn; a slate with no candidate boon offers nothing.
pub(crate) fn offer_step(ctx: &mut Ctx<'_>, after_boss: bool) -> bool {
    let t = &ctx.content.tuning().run;
    let boon = after_boss || ctx.state.rng.roll_bp(Stream::Boon, "boon_offer") < t.offer_chance_bp;
    if boon {
        return boons::offer(ctx);
    }
    if ctx.state.rng.roll_bp(Stream::Event, "event_after_fight") < t.event_after_fight_chance_bp
        && let Some((event, pack_override)) = events::draw(ctx)
    {
        events::trigger(ctx, event, pack_override);
        return ctx.state.pending_choice.is_some();
    }
    false
}

/// A won event fight's `bonus_loot` (spec 06 §3.7), rolled once.
fn bonus(ctx: &mut Ctx<'_>) {
    let content = ctx.content;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let Some(table) = run.pending_bonus_loot.take() else {
        return;
    };
    let m = modifiers::rewards(content, run);
    if let Some(key) = content.key(&table) {
        let from = LootSource::Event {
            table: table.as_str().to_owned(),
        };
        let coin = drop_table(ctx, key, m.loot_bp, m.coin_bp, &from);
        gold(ctx, coin);
    }
}

/// The creatures `combat` killed (`Dead`; a fled or never-activated
/// creature was not killed, ADR-0017), with its pack's multipliers.
fn kills_of(content: &ContentDb, combat: &Combat) -> Vec<PendingKill> {
    let (xp_mult_bp, loot_mult_bp) = combat
        .pack
        .map(|p| content.get(p))
        .map_or((BP, BP), |p| (p.xp_mult_bp, p.loot_mult_bp));
    combat
        .units
        .iter()
        .filter(|u| u.team == Team::Enemy && u.state == UnitState::Dead)
        .filter_map(|u| match u.source {
            UnitSource::Creature { creature, .. } => Some(PendingKill {
                unit: u.id,
                creature: content.get(creature).id.clone(),
                level: u.level,
                xp_mult_bp,
                loot_mult_bp,
            }),
            UnitSource::Hero { .. } => None,
        })
        .collect()
}

/// The reward phase for the run's unpaid kills (`Run.pending_kills`): XP,
/// then loot, then coin. Every party member gets the XP of every kill,
/// kill by kill at its level then (`[PROG-001]`), with one set of events
/// per phase; each kill keeps its own pack's multipliers, the run's apply
/// on top. Nothing when there is no kill. Also called at run end, so a
/// wipe in a boss sequence keeps the packs already killed (ADR-0019, 0004).
/// The last `won` kills are the fight just won's, so their loot names
/// their unit (`LootSource::Kill`); the earlier packs' fights are over,
/// so theirs names only the creature (`LootSource::SequenceKill`).
/// After each kill's own table, a `Boss` kill (with a table or none) whose
/// roll put no Uncommon-or-better equipment in the bag rolls the run's
/// dungeon's `boss_loot_floor` once, with the same source and multipliers
/// (`[PROG-062]`); a boss's floor item is held for the loot roll like its
/// own drops (`[PROG-053]`).
pub(crate) fn pay(ctx: &mut Ctx<'_>, won: usize) {
    let content = ctx.content;
    let now = ctx.state.tick;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let kills = std::mem::take(&mut run.pending_kills);
    let earlier = kills.len().saturating_sub(won);
    // A kill whose creature left the content makes `save::reconcile`
    // abandon the run at load; that run's settle pays the other kills and
    // drops this one.
    let kills: Vec<(usize, &PendingKill, CreatureKey)> = kills
        .iter()
        .enumerate()
        .filter_map(|(i, k)| content.key(&k.creature).map(|c| (i, k, c)))
        .collect();
    if kills.is_empty() {
        return;
    }
    let m = modifiers::rewards(content, run);
    let xp_kills: Vec<XpKill> = kills
        .iter()
        .map(|&(_, k, c)| {
            let def = content.get(c);
            XpKill {
                level: k.level,
                class: def.classification,
                creature_mult_bp: def.xp_mult_bp,
                pack_mult_bp: k.xp_mult_bp,
            }
        })
        .collect();
    for (slot, member) in run.party.iter_mut().enumerate() {
        let slot = u8::try_from(slot).expect("party of 5");
        progression::award_kills(
            ctx.events,
            now,
            content,
            &mut ctx.state.rng,
            slot,
            member,
            &xp_kills,
            m.xp_bp,
        );
        progression::talents::assign_random_defaults(content, member);
    }
    let floor = content
        .by_id(&run.dungeon)
        .and_then(|d| d.boss_loot_floor.as_ref())
        .and_then(|l| content.key(l));
    let mut coin = 0u64;
    let mut book_rolls: Vec<LootSource> = Vec::new();
    for &(i, k, creature) in &kills {
        let def = content.get(creature);
        let table = def.loot.as_ref().and_then(|l| content.key(l));
        let boss = def.classification == Classification::Boss;
        if table.is_none() && !boss {
            continue;
        }
        let creature = def.id.as_str().to_owned();
        let from = if i < earlier {
            LootSource::SequenceKill { creature }
        } else {
            LootSource::Kill {
                unit: k.unit,
                creature,
            }
        };
        let loot_mult_bp = scale(k.loot_mult_bp, m.loot_bp);
        let bag = ctx.state.run.as_ref().map_or(0, |r| r.loot_bag.len());
        if let Some(table) = table {
            let rolled = drop_table(ctx, table, loot_mult_bp, m.coin_bp, &from);
            coin = coin.saturating_add(rolled);
        }
        // The boss loot floor (`[PROG-062]`): a boss whose own table gave
        // no Uncommon-or-better equipment rolls the dungeon's floor once.
        // A consumable never enters the bag, so the bag's new items are
        // exactly the kill's other drops.
        if boss
            && let Some(floor) = floor
            && !gave_gear(content, ctx.state.run.as_ref(), bag)
        {
            let rolled = drop_table(ctx, floor, loot_mult_bp, m.coin_bp, &from);
            coin = coin.saturating_add(rolled);
        }
        if boss {
            book_rolls.push(from);
        }
    }
    // The ability book (`[PROG-072]`): one draw per boss kill, after every
    // other loot draw of the phase, so the drops above keep their draws.
    for from in &book_rolls {
        book(ctx, from);
    }
    gold(ctx, coin);
}

/// One boss kill's ability-book draw (`[PROG-072]`, spec 08 §3.7): a
/// `roll_bp(loot)` below `tuning:loot.book_drop_bp` drops one of the pack's
/// book item into the bag, with a `LootDropped` naming the kill. Not scaled
/// by `loot_mult_bp`. No draw while `book_drop_bp` is 0 or the pack has no
/// book (a test pack), so such packs keep their loot draws.
fn book(ctx: &mut Ctx<'_>, from: &LootSource) {
    let content = ctx.content;
    let chance = content.tuning().loot.book_drop_bp;
    if chance == 0 {
        return;
    }
    let Some(def) = content
        .table::<idle_content::id::kind::Item>()
        .iter()
        .find(|(_, i)| i.ability_book.is_some())
        .map(|(_, i)| i.id.clone())
    else {
        return;
    };
    let state = &mut *ctx.state;
    if state.run.is_none() || state.rng.roll_bp(Stream::Loot, "ability_book") >= chance {
        return;
    }
    let now = state.tick;
    let id = state.ids.item();
    let Some(run) = state.run.as_mut() else {
        return;
    };
    ctx.events.emit(
        now,
        EventKind::LootDropped {
            item_instance: id,
            item: def.as_str().to_owned(),
            count: 1,
            from: from.clone(),
        },
    );
    run.loot_bag.push(ItemInstance {
        id,
        def,
        count: 1,
        obtained: (run.id, now),
        bound_to: None,
        quarantined: false,
        merged: 0,
    });
}

/// Whether the run's loot bag holds an Uncommon-or-better equipment item at
/// or after index `from` (`[PROG-062]`).
fn gave_gear(content: &ContentDb, run: Option<&crate::state::Run>, from: usize) -> bool {
    run.is_some_and(|r| {
        r.loot_bag.iter().skip(from).any(|it| {
            content
                .by_id(&it.def)
                .is_some_and(|d| d.is_uncommon_plus_equipment())
        })
    })
}

/// `a × b / 10 000`.
pub(crate) fn scale(a: u32, b: u32) -> u32 {
    u32::try_from(u64::from(a) * u64::from(b) / u64::from(BP)).unwrap_or(u32::MAX)
}

/// Rolls `table` into the run's loot bag (one `ItemInstance` and one
/// `LootDropped` per drop) and returns its coin; the caller adds the coin
/// with [`gold`]. Used for kills and chests. A consumable is used instead of
/// bagged (ADR-0036 (z), even with no fight left to use it in):
/// `ConsumableUsed`, then its `on_use_aura` on the party once per item of the
/// drop's `count`, each with `RunAuraApplied`; it takes no item id.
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
    let drops = loot::roll(content, &mut state.rng, Stream::Loot, table, loot_mult_bp);
    let coin = loot::coin(content, &mut state.rng, Stream::Loot, table, coin_mult_bp);
    if state.run.is_none() {
        return 0;
    }
    for d in drops {
        let item = content.get(d.item);
        let def = item.id.clone();
        if let Some(aura) = &item.on_use_aura {
            ctx.events.emit(
                now,
                EventKind::ConsumableUsed {
                    item: def.as_str().to_owned(),
                    count: d.count,
                    from: from.clone(),
                },
            );
            for _ in 0..d.count {
                events::apply_aura(ctx, aura, &OutcomeScope::Party);
            }
            continue;
        }
        let state = &mut *ctx.state;
        let id = state.ids.item();
        let Some(run) = state.run.as_mut() else {
            return 0;
        };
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
            quarantined: false,
            merged: 0,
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
