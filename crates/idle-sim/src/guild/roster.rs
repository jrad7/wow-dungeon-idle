//! The roster: guild level and cap (spec 07 §3.3), `DismissHero` and
//! `RenameGuild` (§3.8). Tags: GUILD-002, GUILD-004, GUILD-005, GUILD-026,
//! GUILD-031.

use idle_content::guild::is_valid_guild_name;
use idle_content::tuning::GuildTuning;

use crate::Ctx;
use crate::commands::CommandError;
use crate::events::EventKind;
use crate::state::{Guild, HeroId, Origin};

/// The guild level for `xp`: the largest index `i` of `guild_xp_curve`
/// with `curve[i] <= xp` (`[GUILD-005]`); 0 below the first entry, and at
/// most `u8::MAX` (a longer curve caps there instead of wrapping to 0).
pub(crate) fn level_for(t: &GuildTuning, xp: u64) -> u8 {
    t.guild_xp_curve
        .iter()
        .rposition(|&need| need <= xp)
        .map_or(0, |i| u8::try_from(i).unwrap_or(u8::MAX))
}

/// `min(roster_cap_base + level, roster_cap_max)` (`[GUILD-005]`).
pub(crate) fn roster_cap(t: &GuildTuning, level: u8) -> u8 {
    t.roster_cap_base
        .saturating_add(level)
        .min(t.roster_cap_max)
}

/// `DismissHero` (spec 07 §3.8). The command matrix already rejects it
/// during a run (`[GUILD-026]`). Rejected for a hero not in the roster and
/// for the `Created` hero (`[GUILD-004]`), and for a hero on a mission
/// (`[GUILD-041]`). The hero's equipped items (slot
/// order), then its inventory, are destroyed, one `ItemDestroyed` each:
/// bound items cannot go to the bank or another hero (spec 08 §3.8, issue
/// #33 D3 (b), `[PROG-058]`). Then `HeroDismissed` names them.
pub(crate) fn dismiss(ctx: &mut Ctx<'_>, hero: HeroId) -> Result<(), CommandError> {
    let guild = ctx
        .state
        .guild
        .as_mut()
        .expect("DismissHero is valid in the hub only");
    check_dismiss(guild, hero)?;
    guild.roster.retain(|&id| id != hero);
    let ids: Vec<_> = guild
        .heroes
        .remove(&hero)
        .map(|h| {
            h.equipment
                .into_values()
                .chain(h.inventory)
                .map(|i| i.id)
                .collect()
        })
        .unwrap_or_default();
    for &item in &ids {
        ctx.events
            .emit(ctx.state.tick, EventKind::ItemDestroyed { item });
    }
    ctx.events.emit(
        ctx.state.tick,
        EventKind::HeroDismissed { hero, items: ids },
    );
    Ok(())
}

/// Whether `DismissHero` would accept `hero`: in the roster
/// (`NotInRoster`), not the `Created` hero (`[GUILD-004]`), not on a mission
/// (`[GUILD-041]`). Also checks the dismiss a recruit's accept names
/// (`[GUILD-022]`).
pub(crate) fn check_dismiss(guild: &Guild, hero: HeroId) -> Result<(), CommandError> {
    if !guild.roster.contains(&hero) {
        return Err(CommandError::NotInRoster(hero));
    }
    if guild
        .heroes
        .get(&hero)
        .is_some_and(|h| h.origin == Origin::Created)
    {
        return Err(CommandError::CannotDismissCreated(hero));
    }
    if guild.mission_of(hero).is_some() {
        return Err(CommandError::HeroBusy(hero));
    }
    Ok(())
}

/// `RenameGuild` (spec 07 §3.8): free, with the guild name rules
/// (`[GUILD-002]`; `guild_name_rules`, `[GUILD-031]`). The name is kept
/// as given.
pub(crate) fn rename(ctx: &mut Ctx<'_>, name: String) -> Result<(), CommandError> {
    let rules = &ctx.content.tuning().guild.guild_name_rules;
    if !is_valid_guild_name(&name, rules) {
        return Err(CommandError::InvalidName(name));
    }
    let guild = ctx
        .state
        .guild
        .as_mut()
        .expect("RenameGuild is valid in the hub only");
    guild.name.clone_from(&name);
    ctx.events
        .emit(ctx.state.tick, EventKind::GuildRenamed { name });
    Ok(())
}
