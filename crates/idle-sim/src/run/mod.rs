//! Run structure: spec 06 (tick step 3, spec 03 §3). Tags: RUN-002,
//! RUN-003..007, RUN-018, SIM-020.
//!
//! [`start`] puts a run on the first segment; [`system`] runs the system
//! that owns the run's phase each tick: the walk and its encounter roll
//! ([`walk`]), node arrival ([`nodes`]), combat (spec 04), and the step
//! after a won fight ([`rewards`]: XP, loot, coin, then a boon slate or an
//! event). The roguelike layer: boon slates ([`boons`]), events, their
//! outcomes and the vendor ([`events`]), run auras and the run modifier
//! ([`modifiers`]). Run end: the clear, settlement, abandon, and the
//! summary ([`finish`]).

pub(crate) mod boons;
pub(crate) mod encounter;
pub(crate) mod events;
pub(crate) mod finish;
pub(crate) mod modifiers;
mod nodes;
pub(crate) mod prepare;
mod rewards;
pub(crate) mod rolls;
mod walk;

#[cfg(test)]
mod roguelike_tests;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use idle_content::ContentDb;
use idle_content::id::kind;
use idle_content::id::{DungeonId, ModifierId};
use idle_content::key::{DungeonKey, ModifierKey};
use idle_content::run::ModifierUnlock;

use crate::Ctx;
use crate::commands::CommandError;
use crate::events::{CharacterLook, EventKind, PartyMemberView};
use crate::guild::generate::{GenContext, generate_heroes};
use crate::rng;
use crate::state::{Hero, HeroId, Origin, PartyMember, Run, RunPhase};

/// Step 3: runs the system that owns the current run phase.
pub(crate) fn system(ctx: &mut Ctx<'_>) {
    let Some(run) = &ctx.state.run else {
        return;
    };
    match run.phase {
        // `[RUN-024]`: the tick after `StartRun`.
        RunPhase::Preparing => prepare::begin(ctx),
        RunPhase::Walking => walk::system(ctx),
        RunPhase::InCombat => {
            crate::combat::system(ctx);
            // A wipe ends the run (ADR-0004); settle it now.
            if let Some(RunPhase::Finished(outcome)) =
                ctx.state.run.as_ref().map(|r| r.phase.clone())
            {
                finish::settle(ctx, outcome);
            }
        }
        RunPhase::Rewarding => rewards::system(ctx),
        // Waiting for input or for `AcknowledgeSummary`.
        RunPhase::AwaitingChoice(_) | RunPhase::Finished(_) => {}
    }
}

/// The run goes on after a won fight's reward step or an answered run
/// choice: first the rest of an event outcome (which may start a fight or
/// ask again), then the walk, leaving the segment if its node is done.
pub(crate) fn proceed(ctx: &mut Ctx<'_>) {
    if events::continue_outcome(ctx) {
        return;
    }
    let Some(run) = ctx.state.run.as_mut() else {
        return;
    };
    run.phase = RunPhase::Walking;
    if std::mem::take(&mut run.at_node) {
        nodes::leave(ctx);
    }
}

/// Starts a run (spec 06 §3.1) with a full party of 5 (`[RUN-002]`, the
/// caller fills randoms): a new `RunId`, `Run.seed = run_seed(master_seed,
/// id)` and the per-run streams reseeded from it (`[SIM-020]`), so a run's
/// draws do not depend on anything before it. Emits `RunStarted` and
/// `SegmentEntered` for segment 0, and leaves the run `Preparing`: the next
/// tick starts its preparation fight (spec 06 §3.11, `[RUN-024]`). `StartRun`'s checks (`[RUN-001]`) and
/// the randoms are [`start_command`]'s.
pub(crate) fn start(
    ctx: &mut Ctx<'_>,
    dungeon: DungeonKey,
    party: Vec<PartyMember>,
    modifier: Option<ModifierKey>,
) {
    debug_assert!(ctx.state.run.is_none(), "one run at a time");
    let content = ctx.content;
    let def = content.get(dungeon);
    let id = ctx.state.ids.run();
    let seed = rng::run_seed(ctx.state.master_seed, id);
    ctx.state.rng.begin_run(seed);
    let now = ctx.state.tick;
    let mut run = Run::new(id, def.id.clone(), seed, party, now);
    run.modifier = modifier.map(|m| content.get(m).id.clone());
    let party_view = party_views(content, &run);
    ctx.events.emit(
        now,
        EventKind::RunStarted {
            run: id,
            dungeon: def.id.as_str().to_owned(),
            party: party_view,
            modifiers: run.modifier.iter().map(|m| m.as_str().to_owned()).collect(),
        },
    );
    ctx.state.run = Some(run);
    nodes::enter_segment(ctx, 0);
    if let Some(run) = ctx.state.run.as_mut() {
        run.phase = RunPhase::Preparing;
    }
}

/// The party as `RunStarted` says it and `RunView` keeps saying it (`[PRES-031]`).
pub(crate) fn party_views(content: &ContentDb, run: &Run) -> Vec<PartyMemberView> {
    run.party
        .iter()
        .enumerate()
        .map(|(slot, m)| PartyMemberView {
            slot: u8::try_from(slot).expect("party of 5"),
            hero: m.guild_hero(),
            name: m.hero.name.clone(),
            race: m.hero.race.as_str().to_owned(),
            spec: m.hero.spec.as_str().to_owned(),
            level: m.hero.level,
            rarity: m.hero.rarity,
            look: character_look(content, &m.hero),
        })
        .collect()
}

/// `hero`'s body as a view gives it (ADR-0047). Anything that left the pack is left out
/// rather than a panic: a snapshot reads a run that save loading is about to abandon.
pub(crate) fn character_look(content: &ContentDb, hero: &Hero) -> CharacterLook {
    CharacterLook {
        race_id: content.by_id(&hero.race).map_or(0, |r| r.display.race_id),
        class: hero.class.as_str().to_owned(),
        appearance: hero.appearance,
        gear: hero
            .equipment
            .iter()
            .filter_map(|(&slot, item)| {
                let display = content.by_id(&item.def)?.display_id;
                (display != 0).then_some((slot, display))
            })
            .collect(),
    }
}

/// Whether `guild` may enter `def` (`[PROG-060]`): its faction is listed,
/// the guild level reaches `unlock_min_guild_level`, and every
/// `unlock_requires` dungeon is in `Progress.cleared`.
pub(crate) fn unlocked(
    def: &idle_content::run::DungeonDef,
    guild: &crate::state::Guild,
    progress: &crate::state::Progress,
) -> bool {
    locks(def, guild, progress).next().is_none()
}

/// One reason `guild` may not enter a dungeon yet (`[PROG-060]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lock<'a> {
    /// The dungeon is not for the guild's faction.
    Faction,
    /// The guild level is below this.
    GuildLevel(u8),
    /// This `unlock_requires` dungeon has never been cleared.
    Clear(&'a idle_content::id::DungeonId),
}

/// Every reason [`unlocked`] says no, in the order the spec lists them:
/// faction, guild level, then each uncleared `unlock_requires` in content
/// order. None means the dungeon is open. The dungeon picker shows these
/// (spec 10 §3.7), so the rule and the screen cannot drift apart.
pub(crate) fn locks<'a>(
    def: &'a idle_content::run::DungeonDef,
    guild: &crate::state::Guild,
    progress: &'a crate::state::Progress,
) -> impl Iterator<Item = Lock<'a>> {
    let faction = (!def.factions.contains(&guild.faction)).then_some(Lock::Faction);
    let level = (guild.level < def.unlock_min_guild_level)
        .then_some(Lock::GuildLevel(def.unlock_min_guild_level));
    faction.into_iter().chain(level).chain(
        def.unlock_requires
            .iter()
            .filter(|d| !progress.cleared.contains_key(*d))
            .map(Lock::Clear),
    )
}

/// The dungeons `guild` may not enter yet ([`unlocked`]), in content
/// order: taken before a clear or a guild level-up, then handed to
/// [`emit_unlocked`].
pub(crate) fn locked(
    content: &ContentDb,
    guild: &crate::state::Guild,
    progress: &crate::state::Progress,
) -> Vec<DungeonKey> {
    content
        .table::<kind::Dungeon>()
        .iter()
        .filter(|(_, d)| !unlocked(d, guild, progress))
        .map(|(k, _)| k)
        .collect()
}

/// One `DungeonUnlocked` per dungeon of `was_locked` (from [`locked`])
/// that `guild` may now enter (spec 08 §3.9, §4.5, `[PROG-060]`).
pub(crate) fn emit_unlocked(
    content: &ContentDb,
    guild: &crate::state::Guild,
    progress: &crate::state::Progress,
    was_locked: &[DungeonKey],
    events: &mut crate::events::EventBuffer,
    now: crate::state::Tick,
) {
    for &key in was_locked {
        let def = content.get(key);
        if unlocked(def, guild, progress) {
            events.emit(
                now,
                EventKind::DungeonUnlocked {
                    dungeon: def.id.as_str().to_owned(),
                },
            );
        }
    }
}

/// Whether a run may take `def` (spec 08 §3.9): an `unlock: none`
/// modifier always, a `dungeon_clear` one once a first clear put it in
/// `Progress.unlocked_modifiers` (`[PROG-061]`).
pub(crate) fn modifier_unlocked(
    def: &idle_content::run::ModifierDef,
    progress: &crate::state::Progress,
) -> bool {
    match def.unlock {
        ModifierUnlock::None => true,
        ModifierUnlock::DungeonClear => progress.unlocked_modifiers.contains(&def.id),
    }
}

/// `Command::StartRun` (spec 06 §3.1). `[RUN-001]`: rejected, with nothing
/// changed (`[SIM-003]`), when the dungeon or a modifier is not in content,
/// the dungeon is not for the guild's faction or is locked (`[PROG-060]`:
/// an `unlock_requires` dungeon never cleared, or the guild level below
/// `unlock_min_guild_level`), more than 5 guild members or more than one
/// modifier are named, the modifier is `unlock: dungeon_clear` and not in
/// `Progress.unlocked_modifiers` (`[PROG-061]`), or a named hero is not in
/// the roster or is named twice or is on a mission (`[GUILD-041]`). Queued
/// candidates never refuse it (`[GUILD-054]`, issue #65): with auto-pick on,
/// online, the hub answers the run candidates first
/// (`guild::invite::auto_triage`, ADR-0024 (1)), so repeat runs never leave
/// them to overflow. Then (`[RUN-002]`) the named heroes take the first slots
/// in the order given and `generate_heroes` fills the rest (spec 07 §3.4), and
/// [`start`] begins the run.
pub(crate) fn start_command(
    ctx: &mut Ctx<'_>,
    dungeon: &DungeonId,
    members: &[HeroId],
    modifiers: &[ModifierId],
) -> Result<(), CommandError> {
    let content = ctx.content;
    let guild = ctx
        .state
        .guild
        .as_ref()
        .expect("StartRun is valid in Hub only");
    let key = content
        .key(dungeon)
        .ok_or_else(|| CommandError::UnknownContent(dungeon.as_str().to_owned()))?;
    let def = content.get(key);
    if !unlocked(def, guild, &ctx.state.progress) {
        return Err(CommandError::DungeonLocked(dungeon.as_str().to_owned()));
    }
    if members.len() > 5 {
        return Err(CommandError::TooManyMembers(members.len()));
    }
    for (i, id) in members.iter().enumerate() {
        if members[..i].contains(id) {
            return Err(CommandError::DuplicateMember(*id));
        }
        if !guild.roster.contains(id) || !guild.heroes.contains_key(id) {
            return Err(CommandError::NotInRoster(*id));
        }
        if guild.mission_of(*id).is_some() {
            return Err(CommandError::HeroBusy(*id));
        }
    }
    if modifiers.len() > 1 {
        return Err(CommandError::TooManyModifiers(modifiers.len()));
    }
    let modifier = match modifiers.first() {
        Some(m) => {
            let key = content
                .key(m)
                .ok_or_else(|| CommandError::UnknownContent(m.as_str().to_owned()))?;
            if !modifier_unlocked(content.get(key), &ctx.state.progress) {
                return Err(CommandError::ModifierLocked(m.as_str().to_owned()));
            }
            Some(key)
        }
        None => None,
    };
    // Validated; from here on nothing fails. Auto-pick answers the queue
    // first; it never dismisses, so the named heroes stay (`[SIM-003]`).
    crate::guild::invite::auto_triage(ctx);
    let guild = ctx
        .state
        .guild
        .as_ref()
        .expect("StartRun is valid in Hub only");
    let chosen: Vec<&Hero> = members
        .iter()
        .filter_map(|id| guild.heroes.get(id))
        .collect();
    let fallback_level = guild
        .roster
        .iter()
        .filter_map(|id| guild.heroes.get(id))
        .find(|h| h.origin == Origin::Created)
        .map_or(content.tuning().guild.starting_level, |h| h.level);
    // Queued candidates may join later, so their names are taken too.
    let taken_names: BTreeSet<String> = guild
        .roster
        .iter()
        .filter_map(|id| guild.heroes.get(id))
        .chain(guild.pending_invites.iter().map(|c| &c.hero))
        .map(|h| h.name.to_lowercase())
        .collect();
    let run_id = ctx.state.ids.peek_run();
    let gx = GenContext {
        faction: guild.faction,
        chosen: &chosen,
        fallback_level,
        level_range: content.get(key).level_range,
        taken_names,
        origin: Origin::Random { run: run_id },
        tick: ctx.state.tick,
        forced_specs: &[],
    };
    let count = u8::try_from(5 - chosen.len()).expect("at most 5");
    let mut party: Vec<PartyMember> = chosen
        .iter()
        .map(|&h| PartyMember::new(h.clone(), true))
        .collect();
    let randoms = generate_heroes(content, &mut ctx.state.rng, &mut ctx.state.ids, gx, count);
    party.extend(randoms.into_iter().map(|h| PartyMember::new(h, false)));
    start(ctx, key, party, modifier);
    debug_assert_eq!(ctx.state.run.as_ref().map(|r| r.id), Some(run_id));
    Ok(())
}
