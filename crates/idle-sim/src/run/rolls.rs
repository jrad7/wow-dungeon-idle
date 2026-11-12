//! Boss loot rolls: spec 08 §3.7 "Boss loot rolls", spec 06 §3.5 step 2b
//! (issues #7, #12). Tags: PROG-053, PROG-054, PROG-055, PROG-056, PROG-057.
//!
//! After a boss reward phase, [`hold`] takes the equipment some party
//! member can wear out of the loot bag into `Run.loot_rolls`; [`ask_next`]
//! asks one `LootRoll` (Need, Greed or Pass) per held item, in drop order;
//! [`resolve`] rolls it on the `loot_roll` stream, Need before Greed, and
//! places the item, then asks the next or goes on to the offer step. A Need
//! answer is per guild hero (issue #18): each Needs only where the item is
//! an upgrade for it, as randoms always do.

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::progression::ItemDef;

use crate::Ctx;
use crate::events::{EventKind, LootRollChoice, LootRollEntry};
use crate::loot::equip::upgrade_delta;
use crate::loot::gear::{check_equip, home_slot};
use crate::policy;
use crate::rng::Stream;
use crate::state::{ChoiceContext, ChoiceOption, OptionAction, OptionFacts, PartyMember};

/// The party slots that may roll on `item` (`[PROG-054]`): `check_equip`
/// passes for the member's class at its current level in the item's home
/// slot, the `Command::Equip` rule. Guild heroes and randoms alike; whether
/// and how a guild hero rolls follows the answer ([`resolve`]).
pub(crate) fn eligible(content: &ContentDb, party: &[PartyMember], item: &ItemDef) -> Vec<u8> {
    let slot = home_slot(item.slot_kind);
    party
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            content
                .by_id(&m.hero.class)
                .is_some_and(|class| check_equip(item, class, m.hero.level, slot).is_ok())
        })
        .filter_map(|(i, _)| u8::try_from(i).ok())
        .collect()
}

/// Whether some guild hero in `party` may roll on `item`: Need and Greed
/// are enabled.
pub(crate) fn guild_can_roll(content: &ContentDb, party: &[PartyMember], item: &ItemDef) -> bool {
    eligible(content, party, item)
        .iter()
        .any(|&s| party.get(usize::from(s)).is_some_and(|m| m.is_guild))
}

/// `[PROG-053]`: moves the items the reward phase added to the bag from
/// index `from` on, that some member may roll on, into `Run.loot_rolls`, in
/// drop order. The rest stay in the bag, in order. The items it held are
/// announced in one `LootRollsHeld`; nothing is emitted when none is.
pub(crate) fn hold(ctx: &mut Ctx<'_>, from: usize) {
    let content = ctx.content;
    let now = ctx.state.tick;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let tail = run.loot_bag.split_off(from.min(run.loot_bag.len()));
    let mut held = Vec::new();
    for item in tail {
        let rolled = content
            .by_id(&item.def)
            .is_some_and(|def| !eligible(content, &run.party, def).is_empty());
        if rolled {
            held.push(item.id);
            run.loot_rolls.push(item);
        } else {
            run.loot_bag.push(item);
        }
    }
    if !held.is_empty() {
        ctx.events
            .emit(now, EventKind::LootRollsHeld { items: held });
    }
}

/// The `LootRoll`'s option labels, in option order (`[PROG-054]`).
pub(crate) const OPTION_LABELS: [&str; 3] = ["Need", "Greed", "Pass"];

/// How a member who rolls by its own gear answers on `item` (`[PROG-057]`):
/// Need on an upgrade (`upgrade_delta`), else Greed. Randoms always roll so;
/// guild heroes do when the player answers Need (`[PROG-054]`).
pub(crate) fn upgrade_choice(
    content: &ContentDb,
    member: &PartyMember,
    item: &ItemDef,
) -> LootRollChoice {
    if upgrade_delta(content, &member.hero, item).is_some() {
        LootRollChoice::Need
    } else {
        LootRollChoice::Greed
    }
}

/// Asks the `LootRoll` for the first held item; `true` if a choice is now
/// pending. Options 0 Need and 1 Greed (`take`, enabled only if a guild
/// hero may roll), option 2 Pass (`decline`). A held item content no longer has
/// (a load's reconcile already quarantined it into the bag) is skipped.
pub(crate) fn ask_next(ctx: &mut Ctx<'_>) -> bool {
    let content = ctx.content;
    let Some(run) = ctx.state.run.as_mut() else {
        return false;
    };
    let (item, def) = loop {
        let Some(item) = run.loot_rolls.first() else {
            return false;
        };
        match content.by_id(&item.def) {
            Some(def) => break (item, def),
            None => {
                let item = run.loot_rolls.remove(0);
                run.loot_bag.push(item);
            }
        }
    };
    let roll = guild_can_roll(content, &run.party, def);
    let context = ChoiceContext::LootRoll {
        item_instance: item.id,
        item: item.def.clone(),
    };
    let options = [
        LootRollChoice::Need,
        LootRollChoice::Greed,
        LootRollChoice::Pass,
    ]
    .into_iter()
    .map(|c| {
        let pass = c == LootRollChoice::Pass;
        ChoiceOption {
            label: c.label().to_owned(),
            enabled: pass || roll,
            facts: OptionFacts {
                action: if pass {
                    OptionAction::Decline
                } else {
                    OptionAction::Take
                },
                ..OptionFacts::default()
            },
        }
    })
    .collect();
    policy::request(ctx, ChoiceKind::LootRoll, options, Some(context));
    true
}

/// Applies a `LootRoll` answer to the first held item (`[PROG-054]`,
/// `[PROG-055]`, `[PROG-057]`): every eligible random Needs or Greeds by
/// [`upgrade_choice`]; every eligible guild hero does too when `guild` is
/// Need, and gives `guild` otherwise (Greed, or none on a Pass). If anyone Needs, only the Need rollers draw `1..=100` on the
/// `loot_roll` stream, in slot order; else the Greed rollers do. The highest
/// wins, a tie the earlier slot. A guild win or an item no one rolled on goes
/// into the bag; a random's win leaves the run. `LootRolled`, then [`next`].
pub(crate) fn resolve(ctx: &mut Ctx<'_>, guild: LootRollChoice) {
    let content = ctx.content;
    let now = ctx.state.tick;
    let state = &mut *ctx.state;
    let Some(run) = state.run.as_mut() else {
        return;
    };
    if run.loot_rolls.is_empty() {
        next(ctx);
        return;
    }
    let item = run.loot_rolls.remove(0);
    let def = content.by_id(&item.def);
    let slots = def
        .map(|def| eligible(content, &run.party, def))
        .unwrap_or_default();
    let mut rolls = Vec::new();
    for slot in slots {
        let Some(m) = run.party.get(usize::from(slot)) else {
            continue;
        };
        let choice = match (m.is_guild, guild, def) {
            (true, LootRollChoice::Need, Some(def)) | (false, _, Some(def)) => {
                upgrade_choice(content, m, def)
            }
            (true, answer, _) => answer,
            (false, _, None) => continue,
        };
        if choice == LootRollChoice::Pass {
            continue;
        }
        rolls.push(LootRollEntry {
            slot,
            hero: m.guild_hero(),
            choice,
            roll: None,
        });
    }
    let group = if rolls.iter().any(|r| r.choice == LootRollChoice::Need) {
        LootRollChoice::Need
    } else {
        LootRollChoice::Greed
    };
    for r in rolls.iter_mut().filter(|r| r.choice == group) {
        r.roll = Some(state.rng.range(Stream::LootRoll, "loot_roll", 1u8..=100));
    }
    let winner = winner(&rolls);
    let to_bag = winner.is_none_or(|w| w.hero.is_some());
    let winner = winner.map(|w| w.slot);
    ctx.events.emit(
        now,
        EventKind::LootRolled {
            item_instance: item.id,
            item: item.def.as_str().to_owned(),
            rolls,
            guild,
            winner,
            to_bag,
        },
    );
    if to_bag && let Some(run) = ctx.state.run.as_mut() {
        run.loot_bag.push(item);
    }
    next(ctx);
}

/// The highest roll; on a tie the earliest in `rolls`, which is slot order
/// (`[PROG-054]`). Entries with no roll (a Greed beaten by a Need,
/// `[PROG-057]`) never win. `None` when no one rolled.
pub(crate) fn winner(rolls: &[LootRollEntry]) -> Option<&LootRollEntry> {
    let mut best: Option<(&LootRollEntry, u8)> = None;
    for r in rolls {
        let Some(n) = r.roll else {
            continue;
        };
        if best.is_none_or(|(_, b)| n > b) {
            best = Some((r, n));
        }
    }
    best.map(|(r, _)| r)
}

/// A load dropped a stale `LootRoll` (`save::reconcile::pending_roll`):
/// asks for the next held item, or goes on as after the last roll.
pub(crate) fn ask_again(ctx: &mut Ctx<'_>) {
    next(ctx);
}

/// After a roll: the next held item's `LootRoll`, else the rest of the
/// boss reward step (spec 06 §3.5 step 4: the certain offer), else the run
/// goes on.
fn next(ctx: &mut Ctx<'_>) {
    if ask_next(ctx) {
        return;
    }
    if super::rewards::offer_step(ctx, true) {
        return;
    }
    super::proceed(ctx);
}

/// `[PROG-056]`: held items go into the bag (the run is ending).
pub(crate) fn release(run: &mut crate::state::Run) {
    run.loot_bag.append(&mut run.loot_rolls);
}
