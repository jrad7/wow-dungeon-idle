//! Talents: spec 08 §3.3. Tags: PROG-010, PROG-011, PROG-012.
//!
//! A level in `talent_tiers` queues a pending tier (`super::gain`). The
//! tier is spent by [`pick_command`] (`Command::PickTalent`, in the hub) or,
//! with auto-pick on, by the run-end `TalentPick` choices [`offer_next`]
//! asks one at a time on the summary, before the invite (spec 06 §3.4).
//! [`grant`] is the one place a pick lands: the tier leaves
//! `pending_talent_tiers` and a `TalentPick` joins `Hero.talents`. Combat
//! setup realizes it, as a `Permanent` aura or a kit ability
//! (`combat::setup`, `[PROG-011]`). A random's tiers take its spec's
//! default talent as soon as they are reached
//! ([`assign_random_defaults`]).

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::id::{SpecId, TalentId, kind};

use crate::Ctx;
use crate::commands::CommandError;
use crate::events::EventKind;
use crate::policy;
use crate::state::{
    ChoiceContext, ChoiceOption, GameState, Hero, HeroId, OptionAction, OptionFacts, PartyMember,
    RunOffer, RunPhase, TalentPick,
};

/// The talents a `spec` hero may pick at `tier`, in option order: the
/// spec's `default_talents` entry for the tier first (what a random of
/// that level has, spec 07 §3.4, and what the default `first_option`
/// policy takes), then the others in content key order.
pub(crate) fn options(content: &ContentDb, spec: &SpecId, tier: u8) -> Vec<TalentId> {
    let table = content.table::<kind::Talent>();
    let mut out: Vec<TalentId> = table
        .iter()
        .filter(|(_, t)| &t.spec == spec && t.tier == tier)
        .map(|(_, t)| t.id.clone())
        .collect();
    let default = content
        .by_id(spec)
        .and_then(|s| s.default_talents.iter().find(|t| out.contains(t)));
    if let Some(d) = default {
        let i = out.iter().position(|t| t == d).unwrap_or(0);
        let d = out.remove(i);
        out.insert(0, d);
    }
    out
}

/// Spends `tier` on `talent` for roster hero `hero` (already validated):
/// the tier leaves `pending_talent_tiers`, the pick joins `talents`, and
/// `TalentPicked` is emitted.
pub(crate) fn grant(ctx: &mut Ctx<'_>, hero: HeroId, tier: u8, talent: TalentId) {
    let Some(h) = ctx
        .state
        .guild
        .as_mut()
        .and_then(|g| g.heroes.get_mut(&hero))
    else {
        return;
    };
    if let Some(i) = h.pending_talent_tiers.iter().position(|&t| t == tier) {
        h.pending_talent_tiers.remove(i);
    }
    h.talents.push(TalentPick {
        tier,
        talent: talent.clone(),
    });
    ctx.events.emit(
        ctx.state.tick,
        EventKind::TalentPicked {
            hero,
            talent: talent.as_str().to_owned(),
            tier,
        },
    );
}

/// `Command::PickTalent` (`[PROG-010]`): the hero is in the roster, the
/// talent exists, belongs to the hero's spec, and its tier is pending.
/// Checked before anything changes (`[SIM-003]`).
pub(crate) fn pick_command(
    ctx: &mut Ctx<'_>,
    hero: HeroId,
    talent: &TalentId,
) -> Result<(), CommandError> {
    let h = roster_hero(ctx.state, hero).ok_or(CommandError::NotInRoster(hero))?;
    let def = ctx
        .content
        .by_id(talent)
        .ok_or_else(|| CommandError::UnknownContent(talent.as_str().to_owned()))?;
    if def.spec != h.spec {
        return Err(CommandError::TalentNotOfSpec {
            talent: talent.as_str().to_owned(),
            spec: h.spec.as_str().to_owned(),
        });
    }
    if !h.pending_talent_tiers.contains(&def.tier) {
        return Err(CommandError::TalentTierNotPending {
            hero,
            tier: def.tier,
        });
    }
    let tier = def.tier;
    grant(ctx, hero, tier, talent.clone());
    Ok(())
}

fn roster_hero(state: &GameState, hero: HeroId) -> Option<&Hero> {
    let guild = state.guild.as_ref()?;
    guild
        .roster
        .contains(&hero)
        .then(|| guild.heroes.get(&hero))
        .flatten()
}

/// The next run-end talent pick (`[PROG-012]`): the first roster hero with
/// a pending tier that has talents to offer, and its first such tier. The
/// finished run's guild members come first, in slot order, then the rest of
/// the roster in roster order (spec 08 §3.3 "each hero with a pending
/// tier": a benched hero's tier must not wait indefinitely either). `None` unless auto-pick is
/// on (or the game is simulating offline, `[SIM-042]`): with it off the
/// tiers wait for `PickTalent` in the hub.
fn next_pick(content: &ContentDb, state: &GameState) -> Option<(HeroId, u8, Vec<TalentId>)> {
    if !state.auto_pick() {
        return None;
    }
    let run = state.run.as_ref()?;
    if !matches!(run.phase, RunPhase::Finished(_)) {
        return None;
    }
    let guild = state.guild.as_ref()?;
    let party: Vec<HeroId> = run.party.iter().filter_map(|m| m.guild_hero()).collect();
    let benched = guild
        .roster
        .iter()
        .copied()
        .filter(|id| !party.contains(id));
    party
        .iter()
        .copied()
        .chain(benched)
        .filter_map(|id| roster_hero(state, id))
        .find_map(|h| {
            h.pending_talent_tiers.iter().find_map(|&tier| {
                let talents = options(content, &h.spec, tier);
                (!talents.is_empty()).then_some((h.id, tier, talents))
            })
        })
}

/// Asks the next run-end `TalentPick` (spec 06 §3.4, `[PROG-012]`) if
/// there is one: one option per talent of the tier ([`options`]); the
/// choice's context names the hero and tier, and the run holds them to
/// resolve it. Returns whether it asked.
pub(crate) fn offer_next(ctx: &mut Ctx<'_>) -> bool {
    let content = ctx.content;
    let Some((hero, tier, talents)) = next_pick(content, ctx.state) else {
        return false;
    };
    let options = talents
        .iter()
        .map(|t| ChoiceOption {
            label: content
                .by_id(t)
                .map_or_else(|| t.as_str().to_owned(), |d| d.name.clone()),
            enabled: true,
            facts: OptionFacts {
                action: OptionAction::Take,
                ..OptionFacts::default()
            },
        })
        .collect();
    if let Some(run) = ctx.state.run.as_mut() {
        run.offer = Some(RunOffer::Talent {
            hero,
            tier,
            talents,
        });
    }
    policy::request(
        ctx,
        ChoiceKind::TalentPick,
        options,
        Some(ChoiceContext::TalentPick { hero, tier }),
    );
    true
}

/// The `TalentPick` resolver: the chosen talent is granted, then the
/// summary goes on to the next pick or the invite.
pub(crate) fn resolve(ctx: &mut Ctx<'_>, option: u8) {
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    let Some(RunOffer::Talent {
        hero,
        tier,
        talents,
    }) = run.offer.take()
    else {
        return;
    };
    if let Some(talent) = talents.into_iter().nth(usize::from(option)) {
        grant(ctx, hero, tier, talent);
    }
    crate::run::finish::summary_next(ctx);
}

/// A random (non-guild) party member's pending tiers become its spec's
/// `default_talents` entry for each tier as soon as they are reached (spec
/// 07 §3.4: randoms are not weaker than guild heroes of their level, the
/// same rule generation applies). A tier with no default stays pending.
/// Guild members are untouched: theirs wait for `PickTalent` or the
/// run-end `TalentPick`.
pub(crate) fn assign_random_defaults(content: &ContentDb, m: &mut PartyMember) {
    if m.guild_hero().is_some() || m.hero.pending_talent_tiers.is_empty() {
        return;
    }
    let Some(spec) = content.by_id(&m.hero.spec) else {
        return;
    };
    let h = &mut m.hero;
    h.pending_talent_tiers.retain(|&tier| {
        let default = spec
            .default_talents
            .iter()
            .find(|t| content.by_id(*t).is_some_and(|d| d.tier == tier));
        match default {
            Some(t) => {
                h.talents.push(TalentPick {
                    tier,
                    talent: t.clone(),
                });
                false
            }
            None => true,
        }
    });
}
