//! Starting fights from the walk: spec 06 §3.3 (pack choice), §3.4 (boss
//! nodes). Tags: RUN-006, RUN-007.

use idle_content::ContentDb;
use idle_content::key::{AuraKey, PackKey};

use crate::Ctx;
use crate::abilities::EffectCtx;
use crate::combat::setup::{self, Member};
use crate::combat::threat;
use crate::combat::unit::Combat;
use crate::rng::Stream;
use crate::state::{PartyMember, Run, RunPhase, WipeSite};

/// What kind of fight the run starts; sets `Combat.site` (over
/// `setup::start`'s guess from the pack's creatures).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Random,
    Boss,
}

/// `[RUN-006]`: one `encounter` draw by weight among the dungeon's pack
/// table entries whose `zones` hold `zone`. `None` only for an empty
/// filtered table, which content validation rejects for every zone with an
/// encounter segment.
pub(crate) fn pick_pack(ctx: &mut Ctx<'_>, zone: &str) -> Option<PackKey> {
    let content = ctx.content;
    let run = ctx.state.run.as_ref()?;
    let def = content.by_id(&run.dungeon)?;
    let entries: Vec<_> = def
        .pack_table
        .iter()
        .filter(|e| e.zones.iter().any(|z| z == zone))
        .collect();
    let weights: Vec<u32> = entries.iter().map(|e| e.weight).collect();
    let i = ctx
        .state
        .rng
        .weighted(Stream::Encounter, "encounter_pack", &weights)?;
    content.key(&entries[i].pack)
}

/// Starts a fight with `pack` (spec 04 §3.11): the party as combat
/// `Member`s with their carried vitals and the modifier's `on_party` aura,
/// the modifier's `on_enemies` aura on every creature. Threat changed by
/// `OnCombatStart` triggers is announced now, at the start tick (review of
/// 1.4.2). The run enters `InCombat`.
pub(crate) fn fight(ctx: &mut Ctx<'_>, pack: PackKey, kind: Kind) {
    let content = ctx.content;
    let state = &mut *ctx.state;
    let Some(run) = state.run.as_mut() else {
        return;
    };
    let (party_auras, enemy_auras) = modifier_auras(content, run);
    let members: Vec<Member> = run
        .party
        .iter()
        .map(|m| member(content, m, &party_auras))
        .collect();
    let combat = run.combat.insert(Combat::default());
    let mut ectx = EffectCtx {
        content,
        combat,
        rng: &mut state.rng,
        events: ctx.events,
        now: state.tick,
    };
    // An unsupported effect in a start trigger ends only that step
    // (spec 04 change log, review of 1.4.1); the fight goes on.
    let _ = setup::start(&mut ectx, &members, pack, &enemy_auras);
    threat::flush(&mut ectx.combat.threat, ectx.events, ectx.now);
    // The run knows what the fight is: a random pack holding a
    // boss-classified creature is still a random encounter (spec 06 §4.1).
    ectx.combat.site = match kind {
        Kind::Random => WipeSite::Random,
        Kind::Boss => WipeSite::Boss,
    };
    // A boss sequence goes on with no restore between its packs (§3.4).
    ectx.combat.no_restore = !run.sequence_left.is_empty();
    run.fights = run.fights.saturating_add(1);
    run.steps_since_fight = 0;
    run.phase = RunPhase::InCombat;
}

/// Auras with their stacks, as `setup::start` takes them.
type RunAuras = Vec<(AuraKey, u8)>;

/// The run modifier's party and enemy auras, one stack each (`[RUN-014]`).
fn modifier_auras(content: &ContentDb, run: &Run) -> (RunAuras, RunAuras) {
    let def = run.modifier.as_ref().and_then(|m| content.by_id(m));
    let aura = |a: Option<&idle_content::id::AuraId>| {
        a.and_then(|a| content.key(a))
            .map(|k| (k, 1))
            .into_iter()
            .collect::<Vec<_>>()
    };
    (
        aura(def.and_then(|d| d.on_party.as_ref())),
        aura(def.and_then(|d| d.on_enemies.as_ref())),
    )
}

/// A party member as combat sees it. Ids that left the content pack are
/// dropped (save loading quarantines them first, task 1.8.1).
fn member(content: &ContentDb, m: &PartyMember, run_auras: &[(AuraKey, u8)]) -> Member {
    Member {
        spec: content.key(&m.spec).expect("party spec in content"),
        level: m.level,
        items: m.items.iter().filter_map(|i| content.key(i)).collect(),
        talents: m.talents.iter().filter_map(|t| content.key(t)).collect(),
        traits: m.traits.iter().filter_map(|t| content.key(t)).collect(),
        run_auras: run_auras.to_vec(),
        gambit_overrides: None,
        vitals: m.vitals,
    }
}
