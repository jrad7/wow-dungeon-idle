//! Starting fights from the walk: spec 06 §3.3 (pack choice), §3.4 (boss
//! nodes). Tags: RUN-006, RUN-007.

use idle_content::ContentDb;
use idle_content::key::PackKey;

use crate::Ctx;
use crate::abilities::EffectCtx;
use crate::combat::setup::{self, Member};
use crate::combat::threat;
use crate::combat::unit::Combat;
use crate::rng::Stream;
use crate::run::modifiers;
use crate::state::{FightSite, Run, RunPhase, Tick, WipeSite};

/// What kind of fight the run starts; sets `Combat.site` (over
/// `setup::start`'s guess from the pack's creatures).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Random,
    /// A boss node's fight: its pack, or a sequence's first pack.
    Boss,
    /// A boss sequence's next pack: the wipe site stays the first pack's.
    BossNext,
    /// An event's `Fight` outcome (spec 06 §3.7).
    Event,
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
/// `Member`s with their carried vitals and run auras (the modifier's
/// `on_party`, boons, event auras), the modifier's `on_enemies` aura on
/// every creature. Threat changed by
/// `OnCombatStart` triggers is announced now, at the start tick (review of
/// 1.4.2). The run enters `InCombat`.
pub(crate) fn fight(ctx: &mut Ctx<'_>, pack: PackKey, kind: Kind) {
    let content = ctx.content;
    let state = &mut *ctx.state;
    let Some(run) = state.run.as_mut() else {
        return;
    };
    let pack_id = content.get(pack).id.clone();
    // The wipe site (spec 06 §4.1): a sequence keeps its first pack's, an
    // event fight its event's (`events::act` sets it).
    match kind {
        Kind::Random => run.site = Some(WipeSite::Random { pack: pack_id }),
        Kind::Boss => run.site = Some(WipeSite::Boss { pack: pack_id }),
        Kind::BossNext => {}
        Kind::Event => {
            if !matches!(run.site, Some(WipeSite::Event { .. })) {
                run.site = Some(WipeSite::Random { pack: pack_id });
            }
        }
    }
    let members = members(content, run, state.tick);
    // The final boss (spec 06 §3.8 Enraged) is the boss fight at the clear node.
    let at_clear_node = matches!(kind, Kind::Boss | Kind::BossNext)
        && content
            .by_id(&run.dungeon)
            .and_then(super::finish::clear_index)
            .is_some_and(|i| i == run.segment_index);
    let enemy_auras = modifiers::enemies(content, run, at_clear_node);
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
        Kind::Random => FightSite::Random,
        Kind::Boss | Kind::BossNext => FightSite::Boss,
        Kind::Event => FightSite::Event,
    };
    // A boss sequence goes on with no restore between its packs (§3.4).
    ectx.combat.no_restore = !run.sequence_left.is_empty();
    run.fights = run.fights.saturating_add(1);
    run.steps_since_fight = 0;
    run.phase = RunPhase::InCombat;
}

/// The party as combat sees it: each member with its carried vitals and
/// its run auras (`modifiers::member`) with their carried state, thawed to
/// `now` (ADR-0029). Ids that left the content pack are
/// dropped (save loading abandons a run whose party spec is gone,
/// `save::reconcile`).
pub(crate) fn members(content: &ContentDb, run: &Run, now: Tick) -> Vec<Member> {
    run.party
        .iter()
        .map(|m| Member {
            name: m.hero.name.clone(),
            look: super::character_look(content, &m.hero),
            spec: content.key(&m.hero.spec).expect("party spec in content"),
            level: m.hero.level,
            rarity: m.hero.rarity,
            items: m
                .hero
                .equipment
                .values()
                .filter_map(|i| content.key(&i.def))
                .collect(),
            talents: m
                .hero
                .talents
                .iter()
                .filter_map(|t| content.key(&t.talent))
                .collect(),
            traits: m
                .hero
                .traits
                .iter()
                .filter_map(|t| content.key(t))
                .collect(),
            run_auras: modifiers::member(content, run, m),
            carried: modifiers::carried(content, m, now),
            gambit_overrides: m.hero.gambit_overrides.clone(),
            vitals: m.vitals,
        })
        .collect()
}
