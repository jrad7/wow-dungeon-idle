//! Guild missions: spec 07 §3.10 (issue #61). Tags: GUILD-040..GUILD-044,
//! GUILD-046, GUILD-048.
//!
//! The mission board is redrawn on a game-time timer; `StartMission` takes an
//! offer and sends roster heroes, who are busy until the mission ends;
//! [`system`] finishes missions on their end tick with one outcome roll on
//! stream `mission`, then pays XP and gold; `RecallMission` ends one with no
//! reward. Item and recruit rewards are task I61.4: `MissionFinished`
//! carries them empty until then.
//!
//! Every draw is on [`Stream::Mission`], which is not per run, so a mission
//! that ends during a run does not disturb the run's streams.

use idle_content::ContentDb;
use idle_content::id::MissionDefId;
use idle_content::missions::MissionDef;
use serde::{Deserialize, Serialize};

use crate::Ctx;
use crate::commands::CommandError;
use crate::events::{EventKind, MissionOutcome, MissionXp};
use crate::progression;
use crate::rng::Stream;
use crate::state::{ActiveMission, GameState, Guild, HeroId, MissionId};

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
    guild.mission_board.offers.remove(offer);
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

/// `RecallMission` (`[GUILD-044]`): removes the mission with no draw and no
/// reward; the offer does not come back.
pub(crate) fn recall_command(ctx: &mut Ctx<'_>, mission: MissionId) -> Result<(), CommandError> {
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

/// The `missions` tick system (spec 03 §3 step 4): redraw the board when
/// due (`[GUILD-048]`), then finish every mission whose end has come, in
/// `MissionId` order (`[GUILD-042]`).
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let Some(guild) = ctx.state.guild.as_ref() else {
        return;
    };
    let now = ctx.state.tick;
    if now >= guild.mission_board.refreshes {
        redraw_board(ctx);
    }
    loop {
        let Some(guild) = ctx.state.guild.as_ref() else {
            return;
        };
        // `missions` is kept in id order, so the first due one is next.
        let Some(i) = guild.missions.iter().position(|m| now >= m.ends) else {
            return;
        };
        let m = ctx
            .state
            .guild
            .as_mut()
            .expect("checked above")
            .missions
            .remove(i);
        finish(ctx, m);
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
    let mut eligible: Vec<&MissionDef> = content
        .table::<idle_content::id::kind::Mission>()
        .iter()
        .map(|(_, d)| d)
        .filter(|d| d.min_level <= top)
        .collect();
    let mut offers = Vec::new();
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

/// Spec 07 §3.10 Finishing, steps 1-4 and 7 (items and recruit: I61.4).
/// A mission whose def content lacks was dropped on load (reconcile); one
/// that is still missing here pays nothing.
fn finish(ctx: &mut Ctx<'_>, m: ActiveMission) {
    let content = ctx.content;
    let now = ctx.state.tick;
    let state = &mut *ctx.state;
    let guild = state.guild.as_mut().expect("the system checked");
    let def = content.by_id(&m.def);
    // Heroes the mission still has on the roster, in mission order.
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
    let (outcome, xp, gold) = match def {
        Some(def) if !levels.is_empty() => {
            let o = odds(content, def, &levels);
            let r = state.rng.roll_bp(Stream::Mission, "mission_outcome");
            let outcome = if r < o.fail_bp {
                MissionOutcome::Failed
            } else if r < o.fail_bp + o.crit_bp {
                MissionOutcome::Critical
            } else {
                MissionOutcome::Success
            };
            let rw = &def.rewards;
            let scale = u64::from(match outcome {
                MissionOutcome::Failed => rw.fail_reward_bp,
                MissionOutcome::Success => 10_000,
                MissionOutcome::Critical => rw.crit_reward_bp,
            });
            let pt = &content.tuning().progression;
            let mut xp = Vec::with_capacity(heroes.len());
            for &id in &heroes {
                let hero = guild.heroes.get_mut(&id).expect("filtered above");
                let amount = progression::xp_next(pt, hero.level)
                    .saturating_mul(u64::from(rw.xp_bp_of_level))
                    / BP
                    * scale
                    / BP;
                let g = progression::gain(pt, hero, amount);
                xp.push(MissionXp {
                    hero: id,
                    amount: g.amount,
                    levels: g.levels,
                });
            }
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
            (outcome, xp, gold)
        }
        _ => (MissionOutcome::Failed, Vec::new(), 0),
    };
    ctx.events.emit(
        now,
        EventKind::MissionFinished {
            mission: m.id,
            def: m.def.as_str().to_owned(),
            heroes: m.heroes,
            outcome,
            xp,
            gold_copper: gold,
            items: Vec::new(),
            recruit: None,
        },
    );
}
