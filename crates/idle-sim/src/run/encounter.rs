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
use crate::state::{FightSite, Hero, Run, RunPhase, Tick, WipeSite};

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
            run_auras: modifiers::member(content, run, m),
            carried: modifiers::carried(content, m, now),
            vitals: m.vitals,
            ..hero_member(content, &m.hero).expect("party spec in content")
        })
        .collect()
}

/// A hero as combat sees it with no run behind it: no run auras, full. `None`
/// when content has no such spec. Other ids that left the pack are dropped.
pub(crate) fn hero_member(content: &ContentDb, hero: &Hero) -> Option<Member> {
    Some(Member {
        name: hero.name.clone(),
        look: super::character_look(content, hero),
        spec: content.key(&hero.spec)?,
        level: hero.level,
        rarity: hero.rarity,
        items: hero
            .equipment
            .values()
            .filter_map(|i| {
                let rank = crate::loot::rank::rank(&content.tuning().loot.item_rank, i.merged);
                Some((content.key(&i.def)?, rank))
            })
            .collect(),
        talents: hero
            .talents
            .iter()
            .filter_map(|t| content.key(&t.talent))
            .collect(),
        traits: hero.traits.iter().filter_map(|t| content.key(t)).collect(),
        abilities: hero
            .abilities
            .iter()
            .filter_map(|l| Some((content.key(&l.ability)?, l.quality)))
            .collect(),
        run_auras: Vec::new(),
        carried: Vec::new(),
        gambit_overrides: hero.gambit_overrides.clone(),
        vitals: None,
    })
}
