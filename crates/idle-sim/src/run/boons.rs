//! Boon slates and taking a boon: spec 06 §3.6. Tags: RUN-009, RUN-011,
//! RUN-021, RUN-022.
//!
//! [`slate`] draws a slate from the `boon` stream; [`offer`] turns it into
//! a `BoonPick` choice (the boons in order, then Skip); [`resolve`] applies
//! the pick through the aura engine (`modifiers::add`).

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::key::BoonKey;
use idle_content::run::BoonCategory;

use crate::Ctx;
use crate::events::{BoonOfferView, EventKind};
use crate::policy;
use crate::rng::{Rng, Stream};
use crate::state::{BoonOffer, BoonTaken, ChoiceOption, OptionAction, OptionFacts, Run, RunOffer};

use super::modifiers;

/// The boons a slate may draw from (spec 06 §3.6 step 1), in content
/// order: tier at most the dungeon's, not taken unless stackable below
/// `max_stacks`, its `requires_role` in the party, weight above 0.
fn candidates(content: &ContentDb, run: &Run) -> Vec<BoonKey> {
    let tier = content.by_id(&run.dungeon).map_or(0, |d| d.tier);
    let roles: Vec<_> = run
        .party
        .iter()
        .filter_map(|m| content.by_id(&m.hero.spec).map(|s| s.role))
        .collect();
    content
        .table::<idle_content::id::kind::Boon>()
        .iter()
        .filter(|(_, b)| b.min_dungeon_tier <= tier && b.weight > 0)
        .filter(|(_, b)| b.requires_role.is_none_or(|r| roles.contains(&r)))
        .filter(|(_, b)| {
            run.boons_taken
                .iter()
                .find(|t| t.boon == b.id)
                .is_none_or(|t| b.stackable && t.stacks < b.max_stacks)
        })
        .map(|(k, _)| k)
        .collect()
}

/// Draws a slate of up to `offer_count` distinct boons (spec 06 §3.6 step 2,
/// `[RUN-009]`), all draws from the `boon` stream:
///
/// 1. non-cursed boons by weight; after each draw the remaining boons of
///    the drawn category have their weight divided by
///    `same_category_divisor` (at least 1); a draw never takes a third of
///    one category, nor makes the whole slate one category, while a boon of
///    another category is left;
///    a cursed candidate counts as that other category: the draw stops
///    there and cursed boons fill;
/// 2. cursed boons: if the slate is short, they fill it by weight (then
///    the regular boons left, if cursed runs out too);
///    otherwise one `roll_bp` against `cursed_offer_chance_bp` puts one
///    (by weight) in place of the lowest-weight pick (the later one on a
///    tie).
pub(crate) fn slate(content: &ContentDb, rng: &mut Rng, run: &Run) -> Vec<BoonKey> {
    let t = &content.tuning().run;
    let n = usize::from(t.offer_count);
    let all = candidates(content, run);
    let (cursed, regular): (Vec<BoonKey>, Vec<BoonKey>) = all
        .into_iter()
        .partition(|&k| content.get(k).category == BoonCategory::Cursed);
    let mut weights: Vec<u32> = regular.iter().map(|&k| content.get(k).weight).collect();
    let mut picks: Vec<usize> = Vec::new();
    while picks.len() < n {
        let cat = |i: usize| content.get(regular[i]).category;
        let count = |c: BoonCategory| picks.iter().filter(|&&p| cat(p) == c).count();
        let last = picks.len() + 1 == n;
        let all_one = picks
            .first()
            .is_some_and(|&p| picks.iter().all(|&q| cat(q) == cat(p)));
        let barred = |i: usize| {
            count(cat(i)) >= 2
                || (last && all_one && picks.first().is_some_and(|&p| cat(p) == cat(i)))
        };
        let open = |i: usize| !picks.contains(&i);
        let mut w: Vec<u32> = (0..regular.len())
            .map(|i| if open(i) && !barred(i) { weights[i] } else { 0 })
            .collect();
        if w.iter().all(|&x| x == 0) {
            if !cursed.is_empty() {
                // Cursed is another category: it fills before a third of
                // one category (review of 1.5.3).
                break;
            }
            // Only one category is left: it may fill the slate.
            w = (0..regular.len())
                .map(|i| if open(i) { weights[i] } else { 0 })
                .collect();
        }
        let Some(i) = rng.weighted(Stream::Boon, "boon_slate", &w) else {
            break;
        };
        let drawn = content.get(regular[i]).category;
        picks.push(i);
        for (j, wj) in weights.iter_mut().enumerate() {
            if !picks.contains(&j) && content.get(regular[j]).category == drawn {
                *wj = (*wj / t.same_category_divisor.max(1)).max(1);
            }
        }
    }
    let mut out: Vec<BoonKey> = picks.iter().map(|&i| regular[i]).collect();
    let mut cursed_w: Vec<u32> = cursed.iter().map(|&k| content.get(k).weight).collect();
    if cursed.is_empty() {
        return out;
    }
    if out.len() < n {
        while out.len() < n {
            let Some(i) = rng.weighted(Stream::Boon, "boon_cursed", &cursed_w) else {
                break;
            };
            cursed_w[i] = 0;
            out.push(cursed[i]);
        }
        // Cursed ran out too: the regular boons left fill the slate.
        let mut rest: Vec<u32> = (0..regular.len())
            .map(|i| if picks.contains(&i) { 0 } else { weights[i] })
            .collect();
        while out.len() < n {
            let Some(i) = rng.weighted(Stream::Boon, "boon_slate", &rest) else {
                break;
            };
            rest[i] = 0;
            out.push(regular[i]);
        }
    } else if rng.roll_bp(Stream::Boon, "boon_cursed_roll") < t.cursed_offer_chance_bp
        && let Some(i) = rng.weighted(Stream::Boon, "boon_cursed", &cursed_w)
    {
        let lowest = out
            .iter()
            .enumerate()
            .rev()
            .min_by_key(|(_, k)| content.get(**k).weight)
            .map(|(j, _)| j);
        if let Some(j) = lowest {
            out[j] = cursed[i];
        }
    }
    out
}

/// Draws a slate and, if it holds any boon, asks for a `BoonPick`
/// (`ChoiceRequested`, then `BoonOffered` with the boon ids): one option per boon (its
/// category, tags and weight for the policy), then Skip. Returns whether a
/// choice is now pending.
pub(crate) fn offer(ctx: &mut Ctx<'_>) -> bool {
    let content = ctx.content;
    let state = &mut *ctx.state;
    let Some(run) = state.run.as_ref() else {
        return false;
    };
    let keys = slate(content, &mut state.rng, run);
    if keys.is_empty() {
        return false;
    }
    let offers: Vec<BoonOffer> = keys
        .iter()
        .map(|&k| {
            let b = content.get(k);
            BoonOffer {
                boon: b.id.clone(),
                downside: b.downside.clone(),
            }
        })
        .collect();
    let mut options: Vec<ChoiceOption> = keys
        .iter()
        .map(|&k| {
            let b = content.get(k);
            ChoiceOption {
                label: b.name.clone(),
                enabled: true,
                facts: OptionFacts {
                    action: OptionAction::Take,
                    tags: b.tags.clone(),
                    category: Some(b.category),
                    weight: b.weight,
                    ..OptionFacts::default()
                },
            }
        })
        .collect();
    options.push(ChoiceOption {
        label: "Skip".to_owned(),
        enabled: true,
        facts: OptionFacts {
            action: OptionAction::Decline,
            ..OptionFacts::default()
        },
    });
    let views = offers
        .iter()
        .map(|o| BoonOfferView {
            boon: o.boon.as_str().to_owned(),
            downside: o.downside.as_ref().map(|d| d.as_str().to_owned()),
        })
        .collect();
    if let Some(run) = ctx.state.run.as_mut() {
        run.offer = Some(RunOffer::Boons(offers));
    }
    let id = policy::request(ctx, ChoiceKind::BoonPick, options);
    ctx.events.emit(
        ctx.state.tick,
        EventKind::BoonOffered {
            choice: id,
            boons: views,
        },
    );
    true
}

/// Applies a `BoonPick` answer (`[RUN-011]`): a boon's aura and downside go
/// on the run's aura list through the aura engine, its `boons_taken` entry
/// counts up, `BoonTaken`; Skip pays `skip_gold_copper`. The run then goes
/// on (`run::proceed`).
pub(crate) fn resolve(ctx: &mut Ctx<'_>, option: u8) {
    let content = ctx.content;
    let now = ctx.state.tick;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let Some(RunOffer::Boons(offers)) = run.offer.take() else {
        return;
    };
    match offers.get(usize::from(option)) {
        Some(o) => {
            let Some(key) = content.key(&o.boon) else {
                return;
            };
            let def = content.get(key);
            for aura in std::iter::once(&def.aura).chain(def.downside.iter()) {
                if let Some(a) = content.key(aura) {
                    modifiers::add(content, &mut run.run_auras, a, 1, now);
                }
            }
            let stacks = match run.boons_taken.iter_mut().find(|t| t.boon == o.boon) {
                Some(t) => {
                    t.stacks = t.stacks.saturating_add(1);
                    t.stacks
                }
                None => {
                    run.boons_taken.push(BoonTaken {
                        boon: o.boon.clone(),
                        stacks: 1,
                        tick: now,
                    });
                    1
                }
            };
            ctx.events.emit(
                now,
                EventKind::BoonTaken {
                    boon: o.boon.as_str().to_owned(),
                    stacks,
                },
            );
        }
        None => {
            let coin = content.tuning().run.skip_gold_copper;
            super::rewards::gold(ctx, coin);
        }
    }
}
