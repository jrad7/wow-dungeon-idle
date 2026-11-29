//! The mass-simulation harness's way into a run: spec 12 §3.5 (party
//! specs, `idle-headless simulate`). Tags: TEST-040, TEST-043.
//!
//! [`start_run`] begins one run with a party described by a preset
//! instead of the guild's roster: every member is generated like a run
//! random (spec 07 §3.4), at the preset's level base and, for a fixed
//! composition, with its specs. It skips `StartRun`'s unlock and recruit
//! checks, which are about the player's progress, not the dungeon, and
//! founds a bare guild when there is none, so the run settles normally.
//! Every member then wears the preset's `tuning:gear_presets` set
//! (`[TEST-043]`). Everything after the start is the ordinary run.
//!
//! [`hit_range`] is the other way in, for checking a definition without a run:
//! one effect's numbers between two synthetic units (spec 05 `[ABIL-051]`).

use std::collections::BTreeSet;

use idle_content::ContentDb;
use idle_content::abilities::Effect;
use idle_content::common::{Faction, School};
use idle_content::id::{DungeonId, ModifierId, SpecId, kind};
use idle_content::key::SpecKey;

use crate::combat::formulas::{self, Inputs};
use crate::combat::unit::Power;
use crate::guild::generate::{GenContext, generate_heroes};
use crate::loot::gear;
use crate::state::{Guild, Origin, PartyMember, Phase};
use crate::stats::StatBlock;
use crate::{Game, run};

/// Who goes in (a `party_spec` preset, resolved by the caller).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HarnessParty {
    pub faction: Faction,
    /// The level base: generated levels are this ± `level_jitter`,
    /// clamped to the dungeon's range (spec 07 §3.4 step 4).
    pub level: u8,
    /// Specs for the first slots in order (at most 5); the rest are drawn
    /// by the role fill like any random.
    pub specs: Vec<SpecId>,
    /// The `tuning:gear_presets` set every member wears (`[TEST-043]`);
    /// `"starter"` keeps generation's own kit.
    pub gear: String,
}

/// Why [`start_run`] refused; nothing changed.
#[derive(thiserror::Error, Clone, Debug, PartialEq, Eq)]
pub enum HarnessError {
    #[error("a harness run starts from the hub or a new game, not {0:?}")]
    WrongPhase(Phase),
    #[error("no {0} in the content pack")]
    UnknownContent(String),
    #[error("{dungeon} is not open to the {faction:?}")]
    WrongFaction { dungeon: String, faction: Faction },
    #[error("the guild is {guild:?}, the party {party:?}")]
    GuildFaction { guild: Faction, party: Faction },
    #[error("{0} specs given; a party has 5 slots")]
    TooManySpecs(usize),
    #[error("no gear set `{0}` in tuning:gear_presets")]
    UnknownGearSet(String),
    #[error("no {faction:?} race can play {spec}")]
    SpecNotPlayable { spec: String, faction: Faction },
}

/// Starts a run of `dungeon` with `party` (and `modifier`), from
/// `Phase::NoGuild` (founding a guild named "Harness" of the party's
/// faction) or `Phase::Hub`. Ticking the game then plays it out.
pub fn start_run(
    game: &mut Game,
    dungeon: &DungeonId,
    party: &HarnessParty,
    modifier: Option<&ModifierId>,
) -> Result<(), HarnessError> {
    let phase = game.phase();
    if !matches!(phase, Phase::NoGuild | Phase::Hub) {
        return Err(HarnessError::WrongPhase(phase));
    }
    let content = game.content.clone();
    let unknown = |id: &str| HarnessError::UnknownContent(id.to_owned());
    let key = content
        .key(dungeon)
        .ok_or_else(|| unknown(dungeon.as_str()))?;
    let def = content.get(key);
    if !def.factions.contains(&party.faction) {
        return Err(HarnessError::WrongFaction {
            dungeon: dungeon.as_str().to_owned(),
            faction: party.faction,
        });
    }
    if let Some(guild) = &game.state.guild
        && guild.faction != party.faction
    {
        return Err(HarnessError::GuildFaction {
            guild: guild.faction,
            party: party.faction,
        });
    }
    if party.specs.len() > 5 {
        return Err(HarnessError::TooManySpecs(party.specs.len()));
    }
    let mut specs: Vec<SpecKey> = Vec::with_capacity(party.specs.len());
    for spec in &party.specs {
        let k = content.key(spec).ok_or_else(|| unknown(spec.as_str()))?;
        let class = &content.get(content.spec_class(k)).id;
        let playable = content
            .table::<kind::Race>()
            .iter()
            .any(|(_, r)| r.faction == party.faction && r.allowed_classes.contains(class));
        if !playable {
            return Err(HarnessError::SpecNotPlayable {
                spec: spec.as_str().to_owned(),
                faction: party.faction,
            });
        }
        specs.push(k);
    }
    let gear = content
        .tuning()
        .gear_presets
        .sets
        .get(&party.gear)
        .ok_or_else(|| HarnessError::UnknownGearSet(party.gear.clone()))?;
    let modifier = match modifier {
        Some(m) => Some(content.key(m).ok_or_else(|| unknown(m.as_str()))?),
        None => None,
    };
    // Validated; from here on nothing fails.
    let mut ctx = game.ctx();
    let now = ctx.state.tick;
    let guild = ctx
        .state
        .guild
        .get_or_insert_with(|| Guild::new("Harness".into(), party.faction, now));
    let taken_names: BTreeSet<String> = guild
        .roster
        .iter()
        .filter_map(|id| guild.heroes.get(id))
        .map(|h| h.name.to_lowercase())
        .collect();
    let gx = GenContext {
        faction: party.faction,
        chosen: &[],
        fallback_level: party.level,
        level_range: content.get(key).level_range,
        taken_names,
        origin: Origin::Random {
            run: ctx.state.ids.peek_run(),
        },
        tick: now,
        forced_specs: &specs,
    };
    let members = generate_heroes(&content, &mut ctx.state.rng, &mut ctx.state.ids, gx, 5);
    let obtained = (ctx.state.ids.peek_run(), now);
    let members = members
        .into_iter()
        .map(|mut h| {
            gear::wear_gear_set(&content, &mut ctx.state.ids, &mut h, gear, obtained);
            PartyMember::new(h, false)
        })
        .collect();
    run::start(&mut ctx, key, members, modifier);
    Ok(())
}

#[cfg(test)]
mod tests;

/// One `Damage` or `Heal` effect's numbers, for `idle-headless ability` and
/// `aura` (spec 05 `[ABIL-051]`): the ends and middle of the variance range,
/// plain and critical, with no auras on either unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitRange {
    pub low: i64,
    pub mid: i64,
    pub high: i64,
    pub crit_low: i64,
    pub crit_high: i64,
    pub crit_chance_bp: i64,
}

/// What `effect` does from a unit with `source` stats to one with `target`
/// stats, through the formulas a fight uses; `None` if it is neither a `Damage`
/// nor a `Heal`.
pub fn hit_range(
    content: &ContentDb,
    effect: &Effect,
    source: &StatBlock,
    source_level: u8,
    target: &StatBlock,
) -> Option<HitRange> {
    let t = &content.tuning().combat;
    let power = Power {
        quality_bp: crate::combat::unit::COMMON_BP,
        attack_power: source.attack_power,
        spell_power: source.spell_power,
    };
    let (inputs, heal) = match effect {
        Effect::Damage {
            school,
            kind,
            flat,
            coef_bp,
            scaling,
            crit_bonus_bp,
            ..
        } => (
            Inputs {
                flat: *flat,
                coef_bp: *coef_bp,
                scaling_stat: power.scaled_by(*scaling),
                crit_chance_bp: i64::from(source.crit_bp) + i64::from(*crit_bonus_bp),
                kind: *kind,
                armor: (*school == School::Physical).then_some(target.armor),
                source_level,
                ..Inputs::default()
            },
            false,
        ),
        Effect::Heal {
            flat,
            coef_bp,
            scaling,
            crit_bonus_bp,
        } => (
            Inputs {
                flat: *flat,
                coef_bp: *coef_bp,
                scaling_stat: power.scaled_by(*scaling),
                crit_chance_bp: i64::from(source.crit_bp) + i64::from(*crit_bonus_bp),
                source_level,
                ..Inputs::default()
            },
            true,
        ),
        _ => return None,
    };
    let crit_chance_bp = formulas::crit_chance(inputs.crit_chance_bp, t.crit_cap_bp);
    let at = |variance_roll: u32, crit: bool| {
        let i = Inputs {
            variance_roll,
            // Roll 0 is under any chance above 0, 10000 under none.
            crit_chance_bp: if crit { i64::from(t.crit_cap_bp) } else { 0 },
            crit_roll: if crit { 0 } else { 10_000 },
            ..inputs
        };
        if heal {
            formulas::heal(&i, t).amount
        } else {
            formulas::damage(&i, t).amount
        }
    };
    Some(HitRange {
        low: at(0, false),
        mid: at(5_000, false),
        high: at(9_999, false),
        crit_low: at(0, true),
        crit_high: at(9_999, true),
        crit_chance_bp,
    })
}
