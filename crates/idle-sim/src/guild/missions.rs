//! Guild missions: spec 07 §3.10 (issues #61, #62). Tags: GUILD-040..GUILD-052.
//!
//! The mission board is redrawn on a game-time timer by [`system`];
//! `StartMission` takes an offer and sends roster heroes, who are busy until
//! the mission is collected. A mission past its end tick is *ready* and pays
//! nothing (`[GUILD-050]`); only the player's `CollectMission` finishes it
//! (`[GUILD-051]`, `[GUILD-052]`), with one outcome roll on stream `mission`,
//! then XP, gold, items into the guild bank and a recruit into the candidate
//! queue. `RecallMission` ends a running one with no reward.
//!
//! Every draw is on [`Stream::Mission`], which is not per run, so a mission
//! that ends during a run does not disturb the run's streams.

use idle_content::ContentDb;
use idle_content::id::{ItemId, MissionDefId};
use idle_content::missions::MissionDef;
use serde::{Deserialize, Serialize};

use crate::Ctx;
use crate::commands::CommandError;
use crate::events::{EventKind, MissionOutcome, MissionXp};
use crate::guild::generate::{GenContext, generate_heroes};
use crate::guild::invite;
use crate::loot::{self, gear};
use crate::progression;
use crate::rng::Stream;
use crate::state::{
    ActiveMission, Candidate, GameState, Guild, Hero, HeroId, ItemInstance, ItemInstanceId,
    MissionId, Origin, RunId,
};

const BP: u64 = 10_000;

/// A group's chances on a mission, in basis points; they sum to 10000
/// (spec 07 §3.10 Odds).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissionOdds {
    pub fail_bp: u32,
    pub crit_bp: u32,
    pub success_bp: u32,
}

/// The odds `heroes` would have on `def` (spec 07 §3.10 Odds), for the
/// Missions tab (`[ARCH-040]`); read-only. `None` when the def is unknown,
/// `heroes` is empty, or one is not a roster hero. It does not check the
/// board, the hero count or busy heroes: `StartMission` does.
pub fn mission_odds(
    content: &ContentDb,
    state: &GameState,
    def: &MissionDefId,
    heroes: &[HeroId],
) -> Option<MissionOdds> {
    let def = content.by_id(def)?;
    let guild = state.guild.as_ref()?;
    let levels = levels(guild, heroes)?;
    Some(odds(content, def, &levels))
}

/// The roster levels of `heroes`, in order; `None` if any is not on the
/// roster or there are none.
fn levels(guild: &Guild, heroes: &[HeroId]) -> Option<Vec<u8>> {
    if heroes.is_empty() {
        return None;
    }
    heroes
        .iter()
        .map(|id| {
            guild
                .roster
                .contains(id)
                .then(|| guild.heroes.get(id).map(|h| h.level))
                .flatten()
        })
        .collect()
}

fn odds(content: &ContentDb, def: &MissionDef, levels: &[u8]) -> MissionOdds {
    let t = &content.tuning().guild.missions;
    let n = levels.len().max(1) as u64;
    let mean = levels.iter().map(|&l| u64::from(l)).sum::<u64>() / n;
    let over = mean.saturating_sub(u64::from(def.min_level));
    let extra = (levels.len() as u64).saturating_sub(u64::from(def.min_heroes));
    let bonus = over
        .saturating_mul(u64::from(t.fail_bp_per_level_over))
        .saturating_add(extra.saturating_mul(u64::from(t.fail_bp_per_extra_hero)));
    let fail = u64::from(def.fail_bp)
        .saturating_sub(bonus)
        .max(u64::from(t.fail_bp_min))
        .min(BP);
    let crit = u64::from(def.crit_bp)
        .min(u64::from(t.crit_bp_max))
        .min(BP - fail);
    let fail = u32::try_from(fail).expect("at most 10000");
    let crit = u32::try_from(crit).expect("at most 10000");
    MissionOdds {
        fail_bp: fail,
        crit_bp: crit,
        success_bp: 10_000 - fail - crit,
    }
}

/// `StartMission` (`[GUILD-040]`). Errors in spec order: not on the board,
/// hero count, not in the roster / named twice, busy, below the level.
pub(crate) fn start_command(
    ctx: &mut Ctx<'_>,
    mission: &MissionDefId,
    heroes: &[HeroId],
) -> Result<(), CommandError> {
    let content = ctx.content;
    let guild = ctx
        .state
        .guild
        .as_ref()
        .expect("StartMission is valid in the hub only");
    let offer = guild.mission_board.offers.iter().position(|o| o == mission);
    let (Some(offer), Some(def)) = (offer, content.by_id(mission)) else {
        return Err(CommandError::MissionNotOffered(mission.as_str().to_owned()));
    };
    let n = heroes.len();
    if n < usize::from(def.min_heroes) || n > usize::from(def.max_heroes) {
        return Err(CommandError::MissionHeroCount {
            given: n,
            min: def.min_heroes,
            max: def.max_heroes,
        });
    }
    for (i, id) in heroes.iter().enumerate() {
        if heroes[..i].contains(id) {
            return Err(CommandError::DuplicateMember(*id));
        }
        if !guild.roster.contains(id) || !guild.heroes.contains_key(id) {
            return Err(CommandError::NotInRoster(*id));
        }
    }
    if let Some(&busy) = heroes.iter().find(|&&id| guild.mission_of(id).is_some()) {
        return Err(CommandError::HeroBusy(busy));
    }
    if let Some(&low) = heroes.iter().find(|id| {
        guild
            .heroes
            .get(id)
            .is_some_and(|h| h.level < def.min_level)
    }) {
        return Err(CommandError::HeroBelowMissionLevel {
            hero: low,
            min_level: def.min_level,
        });
    }
    // Validated; from here on nothing fails.
    let now = ctx.state.tick;
    let ends = crate::state::Tick(now.0.saturating_add(u64::from(def.duration_ticks)));
    let id = ctx.state.ids.mission();
    let guild = ctx.state.guild.as_mut().expect("checked above");
    // [GUILD-049] an always-offered def keeps its offer.
    if !def.board_always {
        guild.mission_board.offers.remove(offer);
    }
    guild.missions.push(ActiveMission {
        id,
        def: mission.clone(),
        heroes: heroes.to_vec(),
        started: now,
        ends,
    });
    ctx.events.emit(
        now,
        EventKind::MissionStarted {
            mission: id,
            def: mission.as_str().to_owned(),
            heroes: heroes.to_vec(),
            ends,
        },
    );
    Ok(())
}

/// `RecallMission` (`[GUILD-044]`): removes a running mission with no draw
/// and no reward; the offer does not come back. A ready mission is refused
/// with `MissionReady`, so its rewards cannot be thrown away.
pub(crate) fn recall_command(ctx: &mut Ctx<'_>, mission: MissionId) -> Result<(), CommandError> {
    let now = ctx.state.tick;
    let guild = ctx
        .state
        .guild
        .as_mut()
        .expect("RecallMission is valid in the hub only");
    let i = guild
        .missions
        .iter()
        .position(|m| m.id == mission)
        .ok_or(CommandError::UnknownMission(mission))?;
    if now >= guild.missions[i].ends {
        return Err(CommandError::MissionReady(mission));
    }
    let m = guild.missions.remove(i);
    ctx.events.emit(
        ctx.state.tick,
        EventKind::MissionRecalled {
            mission,
            heroes: m.heroes,
        },
    );
    Ok(())
}

/// `CollectMission` (`[GUILD-051]`): finishes a ready mission (spec 07
/// §3.10 Finishing, steps 1-7), with its draws at command time on stream
/// `mission`. Errors, in order: `UnknownMission`, `MissionNotReady`.
pub(crate) fn collect_command(ctx: &mut Ctx<'_>, mission: MissionId) -> Result<(), CommandError> {
    let now = ctx.state.tick;
    let guild = ctx
        .state
        .guild
        .as_mut()
        .expect("CollectMission is valid in the hub only");
    let i = guild
        .missions
        .iter()
        .position(|m| m.id == mission)
        .ok_or(CommandError::UnknownMission(mission))?;
    let ends = guild.missions[i].ends;
    if now < ends {
        return Err(CommandError::MissionNotReady { ends });
    }
    let m = guild.missions.remove(i);
    finish(ctx, m);
    Ok(())
}

/// The `missions` tick system (spec 03 §3 step 4): redraw the board when
/// due (`[GUILD-048]`). It finishes nothing: a mission past its end waits,
/// ready, for `CollectMission` (`[GUILD-042]`, `[GUILD-050]`).
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let Some(guild) = ctx.state.guild.as_ref() else {
        return;
    };
    if ctx.state.tick >= guild.mission_board.refreshes {
        redraw_board(ctx);
    }
}

/// Spec 07 §3.10 The board, steps 1-3.
fn redraw_board(ctx: &mut Ctx<'_>) {
    let content = ctx.content;
    let t = &content.tuning().guild;
    let state = &mut *ctx.state;
    let guild = state.guild.as_mut().expect("the system checked");
    let top = guild
        .roster
        .iter()
        .filter_map(|id| guild.heroes.get(id))
        .map(|h| h.level)
        .max()
        .unwrap_or(0)
        .max(t.starting_level);
    let (always, mut eligible): (Vec<&MissionDef>, Vec<&MissionDef>) = content
        .table::<idle_content::id::kind::Mission>()
        .iter()
        .map(|(_, d)| d)
        .filter(|d| d.min_level <= top)
        .partition(|d| d.board_always);
    // [GUILD-049] always-offered defs first, in content order, with no draw.
    let mut offers: Vec<_> = always.iter().map(|d| d.id.clone()).collect();
    while offers.len() < usize::from(t.missions.board_size) && !eligible.is_empty() {
        let weights: Vec<u32> = eligible.iter().map(|d| d.board_weight).collect();
        let Some(i) = state
            .rng
            .weighted(Stream::Mission, "mission_board", &weights)
        else {
            break;
        };
        offers.push(eligible.remove(i).id.clone());
    }
    let refreshes = crate::state::Tick(
        state
            .tick
            .0
            .saturating_add(u64::from(t.missions.board_refresh_ticks)),
    );
    guild.mission_board.offers.clone_from(&offers);
    guild.mission_board.refreshes = refreshes;
    ctx.events.emit(
        state.tick,
        EventKind::MissionBoardRefreshed {
            offers: offers.iter().map(|o| o.as_str().to_owned()).collect(),
            refreshes,
        },
    );
}

/// What a finished mission pays (spec 07 §3.10 Finishing, steps 1-6).
struct Payout {
    outcome: MissionOutcome,
    xp: Vec<MissionXp>,
    gold: u64,
    items: Vec<ItemInstanceId>,
    recruit: Option<Hero>,
}

/// Spec 07 §3.10 Finishing, steps 1-7. A mission whose def content lacks
/// was dropped on load (reconcile); one that is still missing here pays
/// nothing.
fn finish(ctx: &mut Ctx<'_>, m: ActiveMission) {
    let content = ctx.content;
    let now = ctx.state.tick;
    let def = content.by_id(&m.def);
    let payout = match def {
        Some(def) => pay(content, ctx.state, def, &m),
        None => None,
    };
    let Payout {
        outcome,
        xp,
        gold,
        items,
        recruit,
    } = payout.unwrap_or(Payout {
        outcome: MissionOutcome::Failed,
        xp: Vec::new(),
        gold: 0,
        items: Vec::new(),
        recruit: None,
    });
    // Step 6: the recruit joins the queue (`[GUILD-045]`, `[GUILD-024]`),
    // never the roster; `CandidateQueued` comes before `MissionFinished`.
    let recruit = recruit.map(|hero| {
        let id = hero.id;
        invite::queue(
            ctx,
            Candidate {
                hero,
                source_run: None,
                mission: Some(m.def.clone()),
                queued_tick: now,
            },
        );
        id
    });
    ctx.events.emit(
        now,
        EventKind::MissionFinished {
            mission: m.id,
            def: m.def.as_str().to_owned(),
            heroes: m.heroes,
            outcome,
            xp,
            gold_copper: gold,
            items,
            recruit,
        },
    );
}

/// Steps 1-6 for a def content has: the roll, XP, gold, items into the
/// bank, and the recruit generated (queued by the caller). `None` when the
/// mission has no roster hero left.
fn pay(
    content: &ContentDb,
    state: &mut GameState,
    def: &MissionDef,
    m: &ActiveMission,
) -> Option<Payout> {
    let now = state.tick;
    let guild = state.guild.as_mut().expect("the system checked");
    // Heroes the mission still has on the roster, in mission order, and
    // their levels before this mission's XP.
    let heroes: Vec<HeroId> = m
        .heroes
        .iter()
        .copied()
        .filter(|id| guild.roster.contains(id) && guild.heroes.contains_key(id))
        .collect();
    let levels: Vec<u8> = heroes
        .iter()
        .filter_map(|id| guild.heroes.get(id).map(|h| h.level))
        .collect();
    if levels.is_empty() {
        return None;
    }
    // 1. Outcome.
    let o = odds(content, def, &levels);
    let r = state.rng.roll_bp(Stream::Mission, "mission_outcome");
    let outcome = if r < o.fail_bp {
        MissionOutcome::Failed
    } else if r < o.fail_bp + o.crit_bp {
        MissionOutcome::Critical
    } else {
        MissionOutcome::Success
    };
    // 2. Scale.
    let rw = &def.rewards;
    let scale = u64::from(match outcome {
        MissionOutcome::Failed => rw.fail_reward_bp,
        MissionOutcome::Success => 10_000,
        MissionOutcome::Critical => rw.crit_reward_bp,
    });
    // 3. XP.
    let pt = &content.tuning().progression;
    let mut xp = Vec::with_capacity(heroes.len());
    for &id in &heroes {
        let hero = guild.heroes.get_mut(&id).expect("filtered above");
        let amount =
            progression::xp_next(pt, hero.level).saturating_mul(u64::from(rw.xp_bp_of_level)) / BP
                * scale
                / BP;
        let mut g = progression::gain(pt, hero, amount);
        // `[PROG-071]`: a mission level-up learns as a run's does; like its
        // talent tiers, it is reported by `MissionFinished`'s levels, with
        // no `AbilityLearned` (there is no party slot).
        progression::learn(content, &mut state.rng, hero, &mut g);
        xp.push(MissionXp {
            hero: id,
            amount: g.amount,
            levels: g.levels,
        });
    }
    // 4. Gold (not run gold: `guild.totals` is left alone, `[GUILD-046]`).
    let mut gold: u64 = 0;
    if let Some([lo, hi]) = rw.copper_per_level {
        for &level in &levels {
            let c = state
                .rng
                .range(Stream::Mission, "mission_gold", lo..=hi.max(lo));
            gold = gold.saturating_add(u64::from(c).saturating_mul(u64::from(level)));
        }
    }
    let gold = gold.saturating_mul(scale) / BP;
    guild.gold_copper = guild.gold_copper.saturating_add(gold);
    let mut items = Vec::new();
    let mut recruit = None;
    if outcome != MissionOutcome::Failed {
        let times = if outcome == MissionOutcome::Critical {
            2
        } else {
            1
        };
        // 5. Items, into the guild bank unbound (`[GUILD-047]`, D2 (b)).
        let mut drops: Vec<(ItemId, u16)> = Vec::new();
        if let Some(table) = rw.loot.as_ref().and_then(|t| content.key(t)) {
            for _ in 0..times {
                drops.extend(
                    loot::roll(content, &mut state.rng, Stream::Mission, table, 10_000)
                        .into_iter()
                        .map(|d| (content.get(d.item).id.clone(), d.count)),
                );
            }
        }
        if let Some(g) = &rw.gear {
            let top = levels.iter().copied().max().unwrap_or(0);
            let pool = gear::mission_gear_pool(content, &g.armor_types, top);
            if !pool.is_empty() {
                for _ in 0..u32::from(g.count) * times {
                    let i = state
                        .rng
                        .range(Stream::Mission, "mission_gear", 0..=pool.len() - 1);
                    drops.push((pool[i].id.clone(), 1));
                }
            }
        }
        for (def, count) in drops {
            let id = state.ids.item();
            guild.bank.items.push(ItemInstance {
                id,
                def,
                count,
                obtained: (RunId(0), now),
                bound_to: None,
                quarantined: false,
                merged: 0,
            });
            items.push(id);
        }
        // 6. Recruit, on Success or Critical alike.
        if rw.recruit {
            recruit = Some(generate_recruit(content, state, def, &levels));
        }
    }
    Some(Payout {
        outcome,
        xp,
        gold,
        items,
        recruit,
    })
}

/// Spec 07 §3.10 Recruit: five randoms as `StartRun` makes them (stream
/// `hero_gen`, `[GUILD-010]`), no chosen heroes, the level base the floor of
/// the mission heroes' mean, the range `[min_level, level_cap]`; one kept by
/// a `mission_recruit` draw.
fn generate_recruit(
    content: &ContentDb,
    state: &mut GameState,
    def: &MissionDef,
    levels: &[u8],
) -> Hero {
    let guild = state.guild.as_ref().expect("the system checked");
    let n = u32::try_from(levels.len().max(1)).unwrap_or(u32::MAX);
    let mean = levels.iter().map(|&l| u32::from(l)).sum::<u32>() / n;
    let cap = content.tuning().progression.level_cap;
    let taken_names = guild
        .roster
        .iter()
        .filter_map(|id| guild.heroes.get(id))
        .map(|h| &h.name)
        .chain(guild.pending_invites.iter().map(|c| &c.hero.name))
        .map(|n| n.to_lowercase())
        .collect();
    let gx = GenContext {
        faction: guild.faction,
        chosen: &[],
        fallback_level: u8::try_from(mean).unwrap_or(u8::MAX),
        level_range: [def.min_level.min(cap), cap],
        taken_names,
        origin: Origin::Mission {
            mission: def.id.clone(),
            tick: state.tick,
        },
        tick: state.tick,
        forced_specs: &[],
    };
    let mut five = generate_heroes(content, &mut state.rng, &mut state.ids, gx, 5);
    let i = state
        .rng
        .range(Stream::Mission, "mission_recruit", 0..=five.len() - 1);
    five.swap_remove(i)
}
