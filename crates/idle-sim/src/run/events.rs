//! Events, their outcomes, and the vendor: spec 06 §3.7. Tags: RUN-012,
//! RUN-013, RUN-021, RUN-022.
//!
//! [`trigger`] asks an event's `EventDecision` (options whose requirement
//! fails, or whose gold cost the run cannot pay, are listed greyed,
//! `[RUN-012]`). [`resolve`] pays the option's cost, draws its outcome from
//! the `event` stream (`[RUN-013]`) and queues its primitives on
//! `Run.outcome_left`; [`continue_outcome`] runs them in order until one
//! starts a fight or a choice (`Fight`, `OfferBoon`, `Vendor`), and the
//! rest wait for that to end (`run::proceed`). [`ask_again`] re-asks a
//! loaded save's pending event whose options content changed (spec 11
//! §3.6).

use idle_content::ContentDb;
use idle_content::abilities::StackRule;
use idle_content::combat::TargetSelector;
use idle_content::common::{ChoiceKind, Role};
use idle_content::id::{AuraId, EventId, PackId};
use idle_content::key::EventKey;
use idle_content::run::{EventCost, EventDef, Outcome, OutcomeScope, Requirement};

use crate::Ctx;
use crate::combat::setup;
use crate::events::{EventKind, LootSource};
use crate::policy;
use crate::rng::Stream;
use crate::state::{
    ChoiceOption, OptionAction, OptionFacts, QueuedOutcome, Run, RunOffer, Vitals, WipeSite,
};

use super::rewards::{self, BP};
use super::{boons, encounter, modifiers};

/// One `event` draw by weight from the dungeon's event table, with the
/// entry's `pack_override`. `None` for an empty table.
pub(crate) fn draw(ctx: &mut Ctx<'_>) -> Option<(EventKey, Option<PackId>)> {
    let content = ctx.content;
    let run = ctx.state.run.as_ref()?;
    let def = content.by_id(&run.dungeon)?;
    let weights: Vec<u32> = def.event_table.iter().map(|e| e.weight).collect();
    let i = ctx
        .state
        .rng
        .weighted(Stream::Event, "event_draw", &weights)?;
    let entry = &def.event_table[i];
    Some((content.key(&entry.event)?, entry.pack_override.clone()))
}

/// The run's entrance event (spec 06 §3.11, `[RUN-026]`): one `event` draw
/// by weight from the dungeon's `prelude_events`, after the preparation
/// fight. `None` for an empty table, and then the run walks on.
pub(crate) fn draw_prelude(ctx: &mut Ctx<'_>) -> Option<EventKey> {
    let content = ctx.content;
    let run = ctx.state.run.as_ref()?;
    let def = content.by_id(&run.dungeon)?;
    let weights: Vec<u32> = def.prelude_events.iter().map(|e| e.weight).collect();
    let i = ctx
        .state
        .rng
        .weighted(Stream::Event, "prelude_draw", &weights)?;
    content.key(&def.prelude_events[i].event)
}

/// Whether the run meets an option's requirement.
fn meets(content: &ContentDb, run: &Run, r: &Requirement) -> bool {
    match r {
        Requirement::PartyHasClass(class) => run.party.iter().any(|m| {
            content
                .key(&m.hero.spec)
                .is_some_and(|s| &content.get(content.spec_class(s)).id == class)
        }),
        Requirement::PartyHasRole(role) => run
            .party
            .iter()
            .any(|m| content.by_id(&m.hero.spec).is_some_and(|s| s.role == *role)),
        Requirement::GoldAtLeastCopper(n) => run.gold_copper >= *n,
    }
}

/// The event's `EventDecision` options: every option listed, enabled when
/// its requirement holds and the run can pay its gold cost (`[RUN-012]`).
fn options(content: &ContentDb, run: &Run, def: &EventDef) -> Vec<ChoiceOption> {
    def.options
        .iter()
        .map(|o| {
            let gold = match o.cost {
                Some(EventCost::GoldCopper(n)) => Some(n),
                _ => None,
            };
            ChoiceOption {
                label: o.label.clone(),
                enabled: o
                    .requirement
                    .as_ref()
                    .is_none_or(|r| meets(content, run, r))
                    && gold.is_none_or(|g| g <= run.gold_copper),
                facts: OptionFacts {
                    action: OptionAction::Take,
                    tags: o.tags.clone(),
                    risk: Some(o.risk),
                    gold_cost_copper: gold,
                    ..OptionFacts::default()
                },
            }
        })
        .collect()
}

/// Emits `EventTriggered` and asks for the event's `EventDecision`
/// ([`options`]). The run's next steps wait for the answer.
pub(crate) fn trigger(ctx: &mut Ctx<'_>, event: EventKey, pack_override: Option<PackId>) {
    let content = ctx.content;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let def = content.get(event);
    let options = options(content, run, def);
    run.offer = Some(RunOffer::Event {
        event: def.id.clone(),
        pack_override,
    });
    ctx.events.emit(
        ctx.state.tick,
        EventKind::EventTriggered {
            event: def.id.as_str().to_owned(),
        },
    );
    if !options.iter().any(|o| o.enabled) {
        // Unreachable for valid content: it guarantees an option with no
        // requirement and no gold cost (spec 06 §5.1, ADR-0020). Backstop:
        // nothing happens.
        if let Some(run) = ctx.state.run.as_mut() {
            run.offer = None;
        }
        return;
    }
    policy::request(ctx, ChoiceKind::EventDecision, options, None);
}

/// Asks the run's pending event offer again from content as it is now,
/// without a second `EventTriggered`: a loaded save whose pending
/// `EventDecision` lists other options than the event has now (spec 11
/// §3.6, task 1.8.5; `save::reconcile::pending_event` dropped the stale
/// choice). With no option enabled (invalid content) the event is skipped
/// and the run goes on, as [`trigger`]'s backstop. An open vendor whose saved
/// stock lost items (task 1.8.11, `save::reconcile::open_vendor`) is asked
/// again from what is left.
pub(crate) fn ask_again(ctx: &mut Ctx<'_>) {
    let content = ctx.content;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    if let Some(RunOffer::Vendor {
        stock,
        price_mult_bp,
    }) = &run.offer
    {
        let (stock, price_mult_bp) = (stock.clone(), *price_mult_bp);
        vendor(ctx, stock, price_mult_bp);
        return;
    }
    let Some(RunOffer::Event { event, .. }) = &run.offer else {
        return;
    };
    let Some(def) = content.by_id(event) else {
        return;
    };
    let options = options(content, run, def);
    if options.iter().any(|o| o.enabled) {
        policy::request(ctx, ChoiceKind::EventDecision, options, None);
    } else {
        run.offer = None;
        super::proceed(ctx);
    }
}

/// Applies an `EventDecision` answer: the cost (gold, or `hp_bp` of every
/// living member's max HP, never below 1 HP), one `event` draw among the
/// option's weighted outcomes (`[RUN-013]`), `EventResolved`, and the
/// outcome's primitives queued for [`continue_outcome`].
pub(crate) fn resolve(ctx: &mut Ctx<'_>, option: u8) {
    let content = ctx.content;
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let Some(RunOffer::Event {
        event,
        pack_override,
    }) = run.offer.take()
    else {
        return;
    };
    let Some(def) = content.by_id(&event) else {
        return;
    };
    let Some(opt) = def.options.get(usize::from(option)) else {
        return;
    };
    match opt.cost {
        Some(EventCost::GoldCopper(n)) => spend(ctx, n),
        Some(EventCost::HpBp(bp)) => {
            let all: Vec<usize> = (0..5).collect();
            change_hp(ctx, &all, |_, max| -pct(max, bp));
        }
        None => {}
    }
    let weights: Vec<u32> = opt.outcomes.iter().map(|o| o.weight).collect();
    let Some(i) = ctx
        .state
        .rng
        .weighted(Stream::Event, "event_outcome", &weights)
    else {
        return;
    };
    ctx.events.emit(
        ctx.state.tick,
        EventKind::EventResolved {
            event: event.as_str().to_owned(),
            option,
            outcome: u8::try_from(i).unwrap_or(u8::MAX),
        },
    );
    let mut actions: Vec<QueuedOutcome> = opt.outcomes[i]
        .actions
        .iter()
        .map(|a| QueuedOutcome {
            event: event.clone(),
            action: a.clone(),
        })
        .collect();
    // The dungeon's `pack_override` replaces the event's fights' packs.
    if let Some(p) = pack_override {
        for a in &mut actions {
            if let Outcome::Fight { pack, .. } = &mut a.action {
                *pack = p.clone();
            }
        }
    }
    if let Some(run) = ctx.state.run.as_mut() {
        // Ahead of anything still queued (an `OfferBoon` chained from an
        // outer outcome finishes first).
        actions.append(&mut run.outcome_left);
        run.outcome_left = actions;
    }
}

/// Runs the queued outcome primitives in order. Returns `true` when one
/// started a fight or asked a choice: the rest wait until it is over.
pub(crate) fn continue_outcome(ctx: &mut Ctx<'_>) -> bool {
    loop {
        let Some(run) = ctx.state.run.as_mut() else {
            return false;
        };
        if run.outcome_left.is_empty() {
            return false;
        }
        let QueuedOutcome { event, action } = run.outcome_left.remove(0);
        if act(ctx, &event, action) {
            return true;
        }
    }
}

/// `max × bp / 10 000` as a signed amount.
fn pct(max: u32, bp: u32) -> i64 {
    i64::try_from(u64::from(max) * u64::from(bp) / u64::from(BP)).unwrap_or(i64::MAX)
}

/// One outcome primitive of `event` (`[RUN-013]`); `true` if it paused
/// the run.
fn act(ctx: &mut Ctx<'_>, event: &EventId, outcome: Outcome) -> bool {
    let content = ctx.content;
    match outcome {
        Outcome::ApplyAura { aura, scope } => {
            apply_aura(ctx, &aura, &scope);
            false
        }
        Outcome::Loot { table } => {
            if let (Some(key), Some(run)) = (content.key(&table), ctx.state.run.as_ref()) {
                let m = modifiers::rewards(content, run);
                let from = LootSource::Event {
                    table: table.as_str().to_owned(),
                };
                let coin = rewards::drop_table(ctx, key, m.loot_bp, m.coin_bp, &from);
                rewards::gold(ctx, coin);
            }
            false
        }
        Outcome::Gold { delta_copper } => {
            if delta_copper >= 0 {
                rewards::gold(ctx, delta_copper.unsigned_abs());
            } else {
                spend(ctx, delta_copper.unsigned_abs());
            }
            false
        }
        Outcome::Heal { pct_bp, scope } => {
            let who = members(ctx, &scope);
            change_hp(ctx, &who, |_, max| pct(max, pct_bp));
            false
        }
        Outcome::Fight { pack, bonus_loot } => {
            let Some(key) = content.key(&pack) else {
                return false;
            };
            if let Some(run) = ctx.state.run.as_mut() {
                run.pending_bonus_loot = bonus_loot;
                // The fight wipes at its own event (spec 06 §4.1).
                run.site = Some(WipeSite::Event {
                    event: event.clone(),
                });
            }
            encounter::fight(ctx, key, encounter::Kind::Event);
            true
        }
        Outcome::OfferBoon => boons::offer(ctx),
        Outcome::Vendor {
            stock,
            price_mult_bp,
        } => vendor(ctx, stock, price_mult_bp),
        Outcome::Nothing => false,
    }
}

/// An `ApplyAura` outcome (or a consumable's `on_use_aura`, bought or
/// looted, ADR-0027, ADR-0036): the aura goes on the run's list (`party`/`run`) or on each member the
/// selector picks, with `RunAuraApplied`.
pub(crate) fn apply_aura(ctx: &mut Ctx<'_>, aura: &AuraId, scope: &OutcomeScope) {
    let content = ctx.content;
    let now = ctx.state.tick;
    let Some(key) = content.key(aura) else {
        return;
    };
    let picked = match scope {
        OutcomeScope::Member(sel) => Some(select(ctx, sel)),
        OutcomeScope::Party | OutcomeScope::Run => None,
    };
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let slots: Vec<u8> = match picked {
        None => {
            modifiers::add_run(content, run, key, 1, now);
            (0..u8::try_from(run.party.len()).unwrap_or(5)).collect()
        }
        Some(picked) => {
            for &i in &picked {
                modifiers::add_member(content, run, i, key, 1, now);
            }
            picked
                .iter()
                .map(|&i| u8::try_from(i).unwrap_or(u8::MAX))
                .collect()
        }
    };
    ctx.events.emit(
        now,
        EventKind::RunAuraApplied {
            aura: aura.as_str().to_owned(),
            slots,
        },
    );
}

/// Pays up to `amount` of the run's coin (`GoldSpent`, none for 0).
fn spend(ctx: &mut Ctx<'_>, amount: u64) {
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let paid = amount.min(run.gold_copper);
    if paid == 0 {
        return;
    }
    run.gold_copper -= paid;
    ctx.events
        .emit(ctx.state.tick, EventKind::GoldSpent { amount: paid });
}

/// The party slots an outcome scope names: `party`/`run` every member,
/// `member` the selector's pick (see [`select`]).
fn members(ctx: &mut Ctx<'_>, scope: &OutcomeScope) -> Vec<usize> {
    match scope {
        OutcomeScope::Party | OutcomeScope::Run => {
            (0..ctx.state.run.as_ref().map_or(0, |r| r.party.len())).collect()
        }
        OutcomeScope::Member(sel) => select(ctx, sel),
    }
}

/// HP / max HP of each member between fights, from its last vitals
/// (`None` = full) and a preview of its hero unit.
fn hp_of(ctx: &Ctx<'_>) -> Vec<(u32, u32, bool)> {
    let content = ctx.content;
    let Some(run) = ctx.state.run.as_ref() else {
        return Vec::new();
    };
    encounter::members(content, run, ctx.state.tick)
        .iter()
        .map(|m| {
            let max = setup::preview(content, m, ctx.state.tick).hp_max();
            match m.vitals {
                None => (max, max, false),
                Some(v) => (v.hp.min(max), max, v.dead),
            }
        })
        .collect()
}

/// Spec 04 target selectors read against the party between fights (a
/// `member` outcome scope): living members only, except `dead_ally`.
/// `self` and `tank` pick the first tank (else slot 0); the lowest-HP
/// selectors the lowest HP share (lowest slot on a tie); `random_ally` one
/// `event` draw; `aura_missing_ally` the first member without that aura
/// among the run auras its next fight mirrors (the run's, the modifier's
/// `on_party`, its own; not one a fight took off it, task 1.4.5);
/// `all_allies` everyone; enemy selectors nobody.
fn select(ctx: &mut Ctx<'_>, sel: &TargetSelector) -> Vec<usize> {
    let content = ctx.content;
    let hp = hp_of(ctx);
    let Some(run) = ctx.state.run.as_ref() else {
        return Vec::new();
    };
    let living: Vec<usize> = (0..hp.len()).filter(|&i| !hp[i].2).collect();
    let share = |i: usize| u64::from(hp[i].0) * 10_000 / u64::from(hp[i].1.max(1));
    match sel {
        TargetSelector::SelfUnit | TargetSelector::Tank => {
            let tank = living.iter().copied().find(|&i| {
                content
                    .by_id(&run.party[i].hero.spec)
                    .is_some_and(|s| s.role == Role::Tank)
            });
            tank.or(living.first().copied()).into_iter().collect()
        }
        TargetSelector::LowestHpAlly | TargetSelector::LowestHpAllyBp => living
            .iter()
            .copied()
            .min_by_key(|&i| (share(i), i))
            .into_iter()
            .collect(),
        TargetSelector::AuraMissingAlly { aura } => living
            .iter()
            .copied()
            .find(|&i| {
                let key = content.key(aura);
                !modifiers::member(content, run, &run.party[i])
                    .iter()
                    .any(|&(k, _)| Some(k) == key)
            })
            .into_iter()
            .collect(),
        TargetSelector::AllAllies => living,
        TargetSelector::DeadAlly => (0..hp.len()).find(|&i| hp[i].2).into_iter().collect(),
        TargetSelector::RandomAlly => {
            if living.is_empty() {
                return Vec::new();
            }
            let n = u32::try_from(living.len()).unwrap_or(1) - 1;
            let i = ctx.state.rng.range(Stream::Event, "event_member", 0..=n);
            vec![living[i as usize]]
        }
        _ => Vec::new(),
    }
}

/// Changes the HP of the living members in `who` by `delta(hp, max)`,
/// kept within 1..=max, and emits `PartyHpChanged` for each that changed.
fn change_hp(ctx: &mut Ctx<'_>, who: &[usize], delta: impl Fn(u32, u32) -> i64) {
    let content = ctx.content;
    let hp = hp_of(ctx);
    let now = ctx.state.tick;
    let Some(run) = ctx.state.run.as_ref() else {
        return;
    };
    let units: Vec<_> = encounter::members(content, run, now)
        .iter()
        .map(|m| setup::preview(content, m, now))
        .collect();
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    for &i in who {
        let (Some(&(cur, max, dead)), Some(m)) = (hp.get(i), run.party.get_mut(i)) else {
            continue;
        };
        if dead {
            continue;
        }
        let new = (i64::from(cur) + delta(cur, max)).clamp(1, i64::from(max.max(1)));
        let new = u32::try_from(new).unwrap_or(max);
        if new == cur {
            continue;
        }
        let resource = m.vitals.map_or(units[i].resource, |v| v.resource);
        m.vitals = Some(Vitals {
            hp: new,
            hp_max: max,
            resource,
            dead: false,
        });
        ctx.events.emit(
            now,
            EventKind::PartyHpChanged {
                slot: u8::try_from(i).unwrap_or(u8::MAX),
                hero: m.guild_hero(),
                delta: i64::from(new) - i64::from(cur),
                hp: new,
                hp_max: max,
            },
        );
    }
}

/// The price of `item` at a vendor: `buy_price_copper × price_mult_bp`.
fn price(content: &ContentDb, item: &idle_content::id::ItemId, mult_bp: u32) -> Option<u64> {
    let def = content.by_id(item)?;
    Some(u64::from(def.buy_price_copper) * u64::from(mult_bp) / u64::from(BP))
}

/// Whether another purchase of `item` could add no stack (ADR-0036 (a),
/// ADR-0038 (a)), read from the run's own list: `refresh` and `ignore` never
/// add one, so they grey once the list holds the `on_use_aura` at all;
/// `add_stack` and `add_stack_refresh` grey at `max_stacks`. An item with no
/// aura adds nothing either: the validator keeps it out of new stock, but a
/// saved visit keeps its stock across a content update. So every item is bought
/// a bounded number of times at any price, and a visit always ends.
pub(crate) fn already_held(
    content: &ContentDb,
    run: &Run,
    item: &idle_content::id::ItemId,
) -> bool {
    let Some(aura) = content.by_id(item).and_then(|d| d.on_use_aura.as_ref()) else {
        return true;
    };
    let Some(def) = content.by_id(aura) else {
        return true;
    };
    run.run_auras.iter().any(|a| {
        &a.aura == aura
            && match def.stack_rule {
                StackRule::Refresh | StackRule::Ignore => true,
                StackRule::AddStack | StackRule::AddStackRefresh => {
                    a.stacks >= def.max_stacks.max(1)
                }
            }
    })
}

/// Asks a `Vendor` choice: one "buy" option per stock item, enabled while
/// the run can pay and the item is not [`already_held`], then Leave (spec
/// 06 §4.7). Always pauses.
fn vendor(ctx: &mut Ctx<'_>, stock: Vec<idle_content::id::ItemId>, price_mult_bp: u32) -> bool {
    let content = ctx.content;
    let Some(run) = ctx.state.run.as_mut() else {
        return false;
    };
    let mut options: Vec<ChoiceOption> = stock
        .iter()
        .map(|item| {
            let cost = price(content, item, price_mult_bp).unwrap_or(u64::MAX);
            ChoiceOption {
                label: content
                    .by_id(item)
                    .map_or_else(|| item.as_str().to_owned(), |d| d.name.clone()),
                enabled: cost <= run.gold_copper && !already_held(content, run, item),
                facts: OptionFacts {
                    action: OptionAction::Take,
                    gold_cost_copper: Some(cost),
                    ..OptionFacts::default()
                },
            }
        })
        .collect();
    options.push(ChoiceOption {
        label: "Leave".to_owned(),
        enabled: true,
        facts: OptionFacts {
            action: OptionAction::Decline,
            ..OptionFacts::default()
        },
    });
    run.offer = Some(RunOffer::Vendor {
        stock,
        price_mult_bp,
    });
    policy::request(ctx, ChoiceKind::Vendor, options, None);
    true
}

/// Applies a `Vendor` answer: a purchase pays (`GoldSpent`, `ItemBought`)
/// and applies the item's `on_use_aura` at once as a run aura on the party
/// (`RunAuraApplied`, ADR-0027; the item is not put in the loot bag), then
/// asks again; Leave ends the visit. Returns whether the vendor is still
/// open.
pub(crate) fn resolve_vendor(ctx: &mut Ctx<'_>, option: u8) -> bool {
    let content = ctx.content;
    let Some(run) = ctx.state.run.as_mut() else {
        return false;
    };
    let Some(RunOffer::Vendor {
        stock,
        price_mult_bp,
    }) = run.offer.take()
    else {
        return false;
    };
    let Some(item) = stock.get(usize::from(option)).cloned() else {
        return false;
    };
    let Some(cost) = price(content, &item, price_mult_bp) else {
        return false;
    };
    if cost > run.gold_copper || already_held(content, run, &item) {
        // A greyed option, or a choice saved before ADR-0036/0038 that still has
        // it enabled: validation passes that one. Nothing is bought, and
        // asking again refreshes its `enabled`.
        return vendor(ctx, stock, price_mult_bp);
    }
    spend(ctx, cost);
    ctx.events.emit(
        ctx.state.tick,
        EventKind::ItemBought {
            item: item.as_str().to_owned(),
            price: cost,
        },
    );
    if let Some(aura) = content.by_id(&item).and_then(|d| d.on_use_aura.as_ref()) {
        apply_aura(ctx, aura, &OutcomeScope::Party);
    }
    vendor(ctx, stock, price_mult_bp)
}
