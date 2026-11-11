//! Boss loot rolls: spec 08 §3.7 "Boss loot rolls", spec 06 §3.5 step 2b
//! (issue #7). Tags: PROG-053, PROG-054, PROG-055, PROG-056.
//!
//! After a boss reward phase, [`hold`] takes the equipment some party
//! member can wear out of the loot bag into `Run.loot_rolls`; [`ask_next`]
//! asks one `LootRoll` (Roll or Pass) per held item, in drop order;
//! [`resolve`] rolls it on the `loot_roll` stream and places the item, then
//! asks the next or goes on to the offer step.

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::progression::ItemDef;

use crate::Ctx;
use crate::events::{EventKind, LootRollEntry};
use crate::loot::gear::{check_equip, home_slot};
use crate::policy;
use crate::rng::Stream;
use crate::state::{ChoiceContext, ChoiceOption, OptionAction, OptionFacts, PartyMember};

/// The party slots that may roll on `item` (`[PROG-054]`): `check_equip`
/// passes for the member's class at its current level in the item's home
/// slot, the `Command::Equip` rule. Guild heroes and randoms alike; whether
/// a guild hero rolls is the answer's.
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

/// Whether some guild hero in `party` may roll on `item`: Roll is enabled.
pub(crate) fn guild_can_roll(content: &ContentDb, party: &[PartyMember], item: &ItemDef) -> bool {
    eligible(content, party, item)
        .iter()
        .any(|&s| party.get(usize::from(s)).is_some_and(|m| m.is_guild))
}

/// `[PROG-053]`: moves the items the reward phase added to the bag from
/// index `from` on, that some member may roll on, into `Run.loot_rolls`, in
/// drop order. The rest stay in the bag, in order.
pub(crate) fn hold(ctx: &mut Ctx<'_>, from: usize) {
    let content = ctx.content;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let tail = run.loot_bag.split_off(from.min(run.loot_bag.len()));
    for item in tail {
        let rolled = content
            .by_id(&item.def)
            .is_some_and(|def| !eligible(content, &run.party, def).is_empty());
        if rolled {
            run.loot_rolls.push(item);
        } else {
            run.loot_bag.push(item);
        }
    }
}

/// Asks the `LootRoll` for the first held item; `true` if a choice is now
/// pending. Option 0 is Roll (`take`, enabled only if a guild hero may
/// roll), option 1 Pass (`decline`). A held item content no longer has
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
    let options = vec![
        ChoiceOption {
            label: "Roll".to_owned(),
            enabled: roll,
            facts: OptionFacts {
                action: OptionAction::Take,
                ..OptionFacts::default()
            },
        },
        ChoiceOption {
            label: "Pass".to_owned(),
            enabled: true,
            facts: OptionFacts {
                action: OptionAction::Decline,
                ..OptionFacts::default()
            },
        },
    ];
    policy::request(ctx, ChoiceKind::LootRoll, options, Some(context));
    true
}

/// Applies a `LootRoll` answer to the first held item (`[PROG-054]`,
/// `[PROG-055]`): every eligible random rolls, and every eligible guild
/// hero too when `roll`; each draws `1..=100` on the `loot_roll` stream in
/// slot order; the highest wins, a tie the earlier slot. A guild win or an
/// item no one rolled on goes into the bag; a random's win leaves the run.
/// `LootRolled`, then [`next`].
pub(crate) fn resolve(ctx: &mut Ctx<'_>, roll: bool) {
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
    let slots = content
        .by_id(&item.def)
        .map(|def| eligible(content, &run.party, def))
        .unwrap_or_default();
    let mut rolls = Vec::new();
    for slot in slots {
        let Some(m) = run.party.get(usize::from(slot)) else {
            continue;
        };
        if m.is_guild && !roll {
            continue;
        }
        let n = state.rng.range(Stream::LootRoll, "loot_roll", 1u8..=100);
        rolls.push(LootRollEntry {
            slot,
            hero: m.guild_hero(),
            roll: n,
        });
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
            passed: !roll,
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
/// (`[PROG-054]`). `None` when no one rolled.
pub(crate) fn winner(rolls: &[LootRollEntry]) -> Option<&LootRollEntry> {
    let mut best: Option<&LootRollEntry> = None;
    for r in rolls {
        if best.is_none_or(|w| r.roll > w.roll) {
            best = Some(r);
        }
    }
    best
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
