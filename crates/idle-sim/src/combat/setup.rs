//! Combat start: spec 04 §3.11. Tags: COMBAT-001, COMBAT-003, COMBAT-020,
//! COMBAT-074, COMBAT-091.
//!
//! [`start`] builds the units of a fight from the party and a pack, mirrors
//! auras onto them, sets the opening ATB, and announces the fight. Heroes
//! and creatures share one `Unit` type and one build path after their
//! stat sources (`[COMBAT-091]`). The run system (`run::encounter`) supplies the
//! party as [`Member`]s once heroes exist (task 1.6).

use std::collections::{BTreeMap, BTreeSet};

use idle_content::ContentDb;
use idle_content::abilities::AuraScope;
use idle_content::combat::{AbilityRef, Gambit};
use idle_content::common::{Rarity, Resource};
use idle_content::key::{AbilityKey, AuraKey, ItemKey, PackKey, SpecKey, TalentKey, TraitKey};
use idle_content::progression::TalentGrant;
use idle_content::run::{ModifierEnemies, Row};

use crate::abilities::triggers::{self, Fired};
use crate::abilities::{EffectCtx, EffectError, auras};
use crate::combat::threat::ThreatTable;
use crate::combat::unit::{
    AuraInstance, Combat, GambitSource, Power, Team, Unit, UnitGambit, UnitSource, UnitState,
};
use crate::events::{CharacterLook, EventKind, UnitSpawn, UnitTotals, UnitVisual};
use crate::rng::Stream;
use crate::state::{FightSite, Tick, UnitId, Vitals};
use crate::stats::{self, StatAdds, StatBlock};
use idle_content::common::BaseStats;

/// What combat needs of one party member (spec 07 `Hero`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Member {
    /// What `UnitSpawn` says of this member; the sim only passes them along.
    pub name: String,
    pub look: CharacterLook,
    pub spec: SpecKey,
    pub level: u8,
    /// Its stat multiplier is the permanent aura `aura:rarity.<rarity>`
    /// (spec 07 §3.4 step 7, `[GUILD-014]`); none when content has none.
    pub rarity: Rarity,
    /// Equipped items (spec 04 §3.2 step 2, their `on_equip_aura`s).
    /// Each with its rank (spec 08 §3.10, `[PROG-075]`), which scales its
    /// converted stats; its aura is not scaled.
    pub items: Vec<(ItemKey, u16)>,
    /// Picked talents, in pick order.
    pub talents: Vec<TalentKey>,
    /// `Hero.abilities` with their quality (spec 05 §5.3): of the spec's
    /// pool, only these are usable (`[ABIL-065]`), each scaled by its
    /// quality (`[ABIL-064]`).
    pub abilities: Vec<(AbilityKey, Rarity)>,
    /// The race's `racial_trait` first, then the hero's traits.
    pub traits: Vec<TraitKey>,
    /// Run-scoped auras the hero carries (boons, run modifiers) with their
    /// stacks, in application order (§3.11 step 2).
    pub run_auras: Vec<(AuraKey, u8)>,
    /// The state the last fight left some of `run_auras` in (by `def`):
    /// mirrored as it is instead of applied fresh (§3.11 step 2: run auras
    /// persist across fights).
    pub carried: Vec<AuraInstance>,
    /// `Hero.gambit_overrides`: replaces the spec's default list before the
    /// trait rules merge in (`[COMBAT-075]`).
    pub gambit_overrides: Option<Vec<Gambit>>,
    /// What the last fight left (spec 04 §3.9); `None` starts full.
    pub vitals: Option<Vitals>,
}

/// The rule as a unit rule; `None` when it names an ability content does
/// not have. Content lists are validated, but a player list
/// (`Hero.gambit_overrides`) is save data and may name a removed ability:
/// that rule is dropped rather than panicking (`[COMBAT-075]`).
fn gambit(content: &ContentDb, rule: &Gambit, source: GambitSource) -> Option<UnitGambit> {
    let ability = match &rule.ability {
        AbilityRef::BasicAttack => None,
        AbilityRef::Ability(id) => Some(content.key(id)?),
    };
    Some(UnitGambit {
        rule: rule.clone(),
        ability,
        source,
    })
}

/// `[COMBAT-074]`: the default list (or the player's, `[COMBAT-075]`), then
/// trait injections, sorted by priority (stable, so insertion order breaks
/// ties).
fn gambits(
    content: &ContentDb,
    list: idle_content::key::GambitListKey,
    player: Option<&[Gambit]>,
    traits: &[TraitKey],
) -> Vec<UnitGambit> {
    let mut out: Vec<UnitGambit> = match player {
        Some(rules) => rules
            .iter()
            .filter_map(|g| gambit(content, g, GambitSource::Player))
            .collect(),
        None => content
            .get(list)
            .gambits
            .iter()
            .filter_map(|g| gambit(content, g, GambitSource::Default(list)))
            .collect(),
    };
    for &t in traits {
        if let Some(g) = &content.get(t).gambit_inject
            && let Some(g) = gambit(content, g, GambitSource::Trait(t))
        {
            out.push(g);
        }
    }
    out.sort_by_key(|g| g.rule.priority);
    out
}

/// `[PROG-011]`: the abilities a talent of the member's spec grants
/// (`TalentGrant::Ability`, a kit addition) that it has not picked and its
/// spec's kit does not already hold. Rules that use them are dropped from
/// the unit's list, so an ability talent is usable exactly when picked.
fn talent_locked(content: &ContentDb, m: &Member) -> BTreeSet<AbilityKey> {
    let spec = content.get(m.spec);
    let picked = |k: TalentKey| m.talents.contains(&k);
    content
        .table::<idle_content::id::kind::Talent>()
        .iter()
        .filter(|&(k, t)| content.key(&t.spec) == Some(m.spec) && !picked(k))
        .filter_map(|(_, t)| match &t.grant {
            TalentGrant::Ability(a) if !spec.kit.contains(a) => content.key(a),
            _ => None,
        })
        .collect()
}

/// `[ABIL-065]`: the member's spec pool abilities it has not learned.
fn unlearned(content: &ContentDb, m: &Member) -> BTreeSet<AbilityKey> {
    content
        .get(m.spec)
        .kit
        .iter()
        .filter_map(|a| content.key(a))
        .filter(|&a| !m.abilities.iter().any(|&(k, _)| k == a))
        .collect()
}

/// A hero unit's own rules at fight start: its spec's default list (or its
/// player list, `[COMBAT-075]`) with its traits' rules merged in
/// (`[COMBAT-074]`), less the rules whose ability talent is not picked
/// (`[PROG-011]`) and those whose pool ability it has not learned
/// (`[ABIL-065]`, whatever the rule's source). Save load rebuilds a fight's
/// hero rules with it when the player list changed on load
/// (`save::reconcile`).
pub(crate) fn hero_gambits(content: &ContentDb, m: &Member) -> Vec<UnitGambit> {
    let list = content
        .key(&content.get(m.spec).gambits)
        .expect("validated: spec gambit list");
    let mut out = gambits(content, list, m.gambit_overrides.as_deref(), &m.traits);
    let mut locked = talent_locked(content, m);
    locked.extend(unlearned(content, m));
    out.retain(|g| g.ability.is_none_or(|a| !locked.contains(&a)));
    out
}

/// `[ABIL-064]`: each learned ability's factor, `quality_power_bp` of its
/// quality; 10000 entries are left out (the unit's default).
pub(crate) fn hero_quality(content: &ContentDb, m: &Member) -> BTreeMap<AbilityKey, u32> {
    let power = &content.tuning().abilities.quality_power_bp;
    m.abilities
        .iter()
        .map(|&(a, q)| (a, *power.get(q)))
        .filter(|&(_, bp)| bp != crate::combat::unit::COMMON_BP)
        .collect()
}

/// A unit with nothing composed yet: full HP and resource follow once the
/// permanent auras are attached.
#[allow(clippy::too_many_arguments, reason = "one unit's sources")]
fn blank(
    id: UnitId,
    team: Team,
    source: UnitSource,
    row: Row,
    level: u8,
    base: BaseStats,
    gear: StatAdds,
    resource_kind: Option<Resource>,
    basic_attack: AbilityKey,
    gambits: Vec<UnitGambit>,
) -> Unit {
    Unit {
        id,
        team,
        source,
        row,
        role: None,
        level,
        base,
        gear,
        stats: StatBlock::default(),
        hp: 0,
        resource_kind,
        resource: 0,
        atb: 0,
        state: UnitState::Ready,
        auras: Vec::new(),
        cooldowns: Default::default(),
        inactive: false,
        optional: false,
        basic_attack,
        quality: BTreeMap::new(),
        gambits,
        forced_target: None,
        cast_targets: Vec::new(),
        regen_carry: 0,
        killer: None,
        spent: Vec::new(),
        down_since: None,
        totals: UnitTotals::new(id),
    }
}

/// Composes stats from `base`, `gear`, and the permanent auras, then fills
/// HP; Mana and Energy start full, Rage at `rage_start`.
fn finish(content: &ContentDb, unit: &mut Unit, permanent: Vec<AuraKey>, now: Tick) {
    auras::attach_permanent(content, unit, permanent, now);
    unit.hp = unit.hp_max();
    let tuning = &content.tuning().combat;
    unit.resource = match unit.resource_kind {
        Some(Resource::Rage) => tuning.rage_start.min(unit.stats.resource_max),
        Some(_) => unit.stats.resource_max,
        None => 0,
    };
}

fn hero(content: &ContentDb, id: UnitId, slot: u8, m: &Member, now: Tick) -> Unit {
    let spec = content.get(m.spec);
    let class = content.get(content.spec_class(m.spec));
    let items: Vec<_> = m.items.iter().map(|&(i, r)| (content.get(i), r)).collect();
    let basic = spec.basic_attack.as_ref().unwrap_or(&class.basic_attack);
    let mut unit = blank(
        id,
        Team::Party,
        UnitSource::Hero { slot, spec: m.spec },
        Row::Front,
        m.level,
        stats::class_base(class, m.level),
        stats::gear(content, m.spec, items.iter().copied()),
        Some(spec.resource.unwrap_or(class.resource)),
        content.key(basic).expect("validated: basic attack"),
        hero_gambits(content, m),
    );
    unit.role = Some(spec.role);
    unit.quality = hero_quality(content, m);
    // The rarity multiplier first (it scales base stats, spec 07 §3.4
    // step 7), then spec 04 §3.2 steps 3–5: talents, traits, item auras.
    // A rarity whose multiplier is 10000 adds nothing, so it carries no
    // aura even if the pack defines one (the validator allows none).
    let rarity_aura = (*content.tuning().guild.rarity_stat_mult_bp.get(m.rarity) != 10_000)
        .then(|| {
            content
                .table::<idle_content::id::kind::Aura>()
                .key_str(&m.rarity.aura_id())
        })
        .flatten();
    let talent_auras = m
        .talents
        .iter()
        .filter_map(|&t| match &content.get(t).grant {
            TalentGrant::Aura(a) => content.key(a),
            TalentGrant::Ability(_) => None,
        });
    let trait_auras = m
        .traits
        .iter()
        .filter_map(|&t| content.get(t).aura.as_ref().and_then(|a| content.key(a)));
    let item_auras = items
        .iter()
        .filter_map(|(i, _)| i.on_equip_aura.as_ref().and_then(|a| content.key(a)));
    let permanent = rarity_aura
        .into_iter()
        .chain(talent_auras)
        .chain(trait_auras)
        .chain(item_auras)
        .collect();
    finish(content, &mut unit, permanent, now);
    unit
}

/// A member's hero unit as the next fight would build it, before its
/// vitals: stats from gear, talents, traits, and its run auras, full HP and
/// resource. No events, no RNG. The run reads HP between fights from it
/// (spec 06 §3.7 `Heal`, an HP cost).
pub(crate) fn preview(content: &ContentDb, m: &Member, now: Tick) -> Unit {
    let mut unit = hero(content, UnitId(0), 0, m, now);
    for &(aura, stacks) in &m.run_auras {
        if let Some(inst) = m.carried.iter().find(|i| i.def == aura) {
            unit.auras.push(inst.clone());
            continue;
        }
        auras::apply_to(
            content,
            &mut unit.auras,
            aura,
            stacks.max(1),
            None,
            None,
            Power::default(),
            now,
        );
    }
    auras::recompose(content, &mut unit);
    unit.hp = unit.hp_max();
    if !matches!(unit.resource_kind, Some(Resource::Rage)) {
        unit.resource = unit.stats.resource_max;
    }
    unit
}

/// Builds the fight's units, mirrors auras, sets the ATB, and announces it
/// (spec 04 §3.11), replacing `ctx.combat`:
///
/// 1. party units get ids `0..` in slot order, then the pack's creatures in
///    pack order (`[COMBAT-020]`); each creature's level is one `encounter`
///    draw in its `level` range;
/// 2. each member's run auras are applied to its unit, but for a `Combat`
///    one (a run modifier's `on_party`) on a member carried dead, as a dead
///    unit holds none (spec 04 §3.9), and `enemy_auras`
///    (run modifiers' `on_enemies`, spec 06) to every creature its
///    [`ModifierEnemies`] filter takes (`final_boss` reads as `bosses`: the
///    run passes it only for the fight at the clear node);
/// 3. the pack's `opening_auras` are applied to its first unit (the boss or
///    pack leader the script belongs to);
/// 4. `atb = party_atb_start_bp | enemy_atb_start_bp`, plus
///    `roll_bp(combat) × atb_jitter_bp / 10000`, one draw per unit in id
///    order, capped at `atb_full`;
/// 5. a member with `vitals` takes them over the full start: HP (at least
///    1, at most max), Mana/Energy (at most max; Rage keeps `rage_start`),
///    or `Dead` (after its run auras, so a `NoResurrect` hero keeps the
///    flag that leaves it dead after the fight);
/// 6. `CombatStarted`, then the `OnStackMax` triggers of the auras steps
///    2–3 brought to `max_stacks` (in the order they got there), then every
///    unit's `OnCombatStart` triggers.
///
/// `CombatStarted` is the fight's first event: it goes into the event log
/// ahead of the events steps 2–3 emitted (`AuraApplied` and whatever their
/// triggers do), so an event-only consumer (`[SIM-050]`, spec 10) learns
/// the unit ids before any event names them. Its spawns describe the units
/// as set up (stats with the run and opening auras on, carried HP).
/// (Task 1.4.8, spec 04 change log.) Setup's `OnStackMax` waits for step 6
/// so its `Damage`/`Heal`/`ResourceChanged` start from the carried vitals,
/// and a hero carried dead fires none (task 1.4.9).
pub(crate) fn start(
    ctx: &mut EffectCtx<'_>,
    party: &[Member],
    pack: PackKey,
    enemy_auras: &[(AuraKey, u8, ModifierEnemies)],
) -> Result<(), EffectError> {
    build(ctx, party, Some(pack), enemy_auras)
}

/// A run's preparation fight (spec 06 §3.11, `[RUN-024]`): [`start`] with
/// the party alone, no pack and no enemy, `Combat.site = Prepare`, announced
/// as `CombatStarted { pack: "", prepare: true }`.
pub(crate) fn start_preparation(
    ctx: &mut EffectCtx<'_>,
    party: &[Member],
) -> Result<(), EffectError> {
    build(ctx, party, None, &[])
}

/// [`start`] and [`start_preparation`]: `pack: None` is a preparation fight.
fn build(
    ctx: &mut EffectCtx<'_>,
    party: &[Member],
    pack: Option<PackKey>,
    enemy_auras: &[(AuraKey, u8, ModifierEnemies)],
) -> Result<(), EffectError> {
    let content = ctx.content;
    let now = ctx.now;
    let mut units = Vec::new();
    for (slot, m) in party.iter().enumerate() {
        let id = UnitId(u32::try_from(units.len()).expect("small"));
        units.push(hero(
            content,
            id,
            u8::try_from(slot).expect("party of 5"),
            m,
            now,
        ));
    }
    let pack_def = pack.map(|p| content.get(p));
    let entries = pack_def.map_or(&[][..], |p| p.units.as_slice());
    for (index, entry) in entries.iter().enumerate() {
        let key = content
            .key(&entry.creature)
            .expect("validated: pack creature");
        let def = content.get(key);
        let [lo, hi] = def.level;
        let level = ctx
            .rng
            .range(Stream::Encounter, "creature_level", lo..=hi.max(lo));
        let list = content
            .key(&def.gambits)
            .expect("validated: creature gambit list");
        let basic = content
            .key(&def.basic_attack)
            .expect("validated: basic attack");
        let index = u8::try_from(index).expect("packs hold at most 6");
        let mut unit = blank(
            UnitId(u32::try_from(units.len()).expect("small")),
            Team::Enemy,
            UnitSource::Creature {
                creature: key,
                index,
            },
            entry.row,
            level,
            stats::creature_base(def, level),
            StatAdds::default(),
            def.resource,
            basic,
            gambits(content, list, None, &[]),
        );
        unit.inactive = entry.inactive_at_start;
        unit.optional = entry.optional;
        finish(content, &mut unit, Vec::new(), now);
        units.push(unit);
    }
    let boss = units
        .iter()
        .any(|u| crate::combat::gambits::is_boss(content, u));
    *ctx.combat = Combat {
        units,
        started: now,
        threat: ThreatTable::default(),
        // A trace someone asked for stays on across fights.
        explain: ctx.combat.explain.take(),
        site: if pack.is_none() {
            FightSite::Prepare
        } else if boss {
            FightSite::Boss
        } else {
            FightSite::Random
        },
        result: None,
        no_restore: false,
        pack,
        ended: None,
    };

    // An effect error ends only that step; the rest of the start still runs
    // and the first error is returned (as in `combat::tick`).
    let mut first = Ok(());
    // Where `CombatStarted` goes: before the setup's own events (step 6).
    let announce_at = ctx.events.mark();
    let mut keep = |r: Result<(), EffectError>| {
        if first.is_ok() {
            first = r;
        }
    };
    // Auras that reached `max_stacks` in steps 2–3: their `OnStackMax`
    // fires after the announcement and the carried vitals (task 1.4.9).
    let mut at_max: Vec<(UnitId, AuraKey)> = Vec::new();
    let mut held = |ctx: &mut EffectCtx<'_>, id: UnitId, aura: AuraKey, stacks: u8| {
        if auras::apply_held(
            ctx,
            id,
            aura,
            stacks,
            None,
            None,
            crate::combat::unit::COMMON_BP,
        ) {
            at_max.push((id, aura));
        }
    };
    for (slot, m) in party.iter().enumerate() {
        let id = UnitId(u32::try_from(slot).expect("small"));
        let dead = m.vitals.is_some_and(|v| v.dead);
        for &(aura, stacks) in &m.run_auras {
            if dead && content.get(aura).scope == AuraScope::Combat {
                continue;
            }
            match m.carried.iter().find(|i| i.def == aura) {
                Some(inst) => auras::mirror(ctx, id, inst.clone()),
                None => held(ctx, id, aura, stacks.max(1)),
            }
        }
    }
    let first_enemy = UnitId(u32::try_from(party.len()).expect("small"));
    for i in party.len()..ctx.combat.units.len() {
        let id = ctx.combat.units[i].id;
        let boss = crate::combat::gambits::is_boss(content, &ctx.combat.units[i]);
        for &(aura, stacks, on) in enemy_auras {
            let takes = match on {
                ModifierEnemies::All => true,
                ModifierEnemies::Bosses | ModifierEnemies::FinalBoss => boss,
                ModifierEnemies::NonBosses => !boss,
            };
            if takes {
                held(ctx, id, aura, stacks.max(1));
            }
        }
    }
    if let Some(pack_def) = pack_def
        && ctx.combat.unit(first_enemy).is_some()
    {
        for a in &pack_def.opening_auras {
            let aura = content.key(a).expect("validated: opening aura");
            held(ctx, first_enemy, aura, 1);
        }
    }

    let tuning = &content.tuning().combat;
    for i in 0..ctx.combat.units.len() {
        let roll = ctx.rng.roll_bp(Stream::Combat, "atb_jitter");
        let unit = &mut ctx.combat.units[i];
        let start = match unit.team {
            Team::Party => tuning.party_atb_start_bp,
            Team::Enemy => tuning.enemy_atb_start_bp,
        };
        let jitter = u64::from(roll) * u64::from(tuning.atb_jitter_bp) / 10_000;
        let atb = u64::from(start).saturating_add(jitter);
        unit.atb = u32::try_from(atb).unwrap_or(u32::MAX).min(tuning.atb_full);
    }
    for (slot, m) in party.iter().enumerate() {
        if let (Some(v), Some(unit)) = (m.vitals, ctx.combat.units.get_mut(slot)) {
            carry(unit, v, now);
        }
    }

    let spawns = ctx
        .combat
        .units
        .iter()
        .map(|u| {
            spawn(content, u, |slot| {
                party.get(usize::from(slot)).map(|m| {
                    let abilities = m
                        .abilities
                        .iter()
                        .map(|&(a, q)| (content.table().id_of(a).to_owned(), q))
                        .collect();
                    (m.name.as_str(), &m.look, abilities)
                })
            })
        })
        .collect();
    ctx.events.insert_at(
        announce_at,
        now,
        EventKind::CombatStarted {
            pack: pack.map_or_else(String::new, |p| content.table().id_of(p).to_owned()),
            units: spawns,
            prepare: pack.is_none(),
        },
    );
    for (id, aura) in at_max {
        keep(triggers::fire(ctx, id, Fired::StackMax, Some(aura), 1));
    }
    for i in 0..ctx.combat.units.len() {
        let id = ctx.combat.units[i].id;
        keep(triggers::fire(ctx, id, Fired::CombatStart, None, 1));
    }
    first
}

/// A member's hero unit as the next fight would start it: [`preview`] with step 5's carried vitals
/// over it. No events, no RNG. What the walk's party frames read (`snapshot::party_vitals`).
pub(crate) fn between_fights(content: &ContentDb, m: &Member, now: Tick) -> Unit {
    let mut unit = preview(content, m, now);
    if let Some(v) = m.vitals {
        carry(&mut unit, v, now);
    }
    unit
}

/// Step 5: a member's state from the last fight, between fights in a run.
fn carry(unit: &mut crate::combat::unit::Unit, v: Vitals, now: Tick) {
    if v.dead {
        unit.hp = 0;
        unit.atb = 0;
        unit.state = UnitState::Dead;
        unit.down_since = Some(now);
        return;
    }
    unit.hp = v.hp.clamp(1, unit.hp_max().max(1));
    if matches!(unit.resource_kind, Some(Resource::Mana | Resource::Energy)) {
        unit.resource = v.resource.min(unit.stats.resource_max);
    }
}

/// `u` as `CombatStarted` describes it; `snapshot()`'s view reuses it. `member` gives a party
/// slot's name and body, which a [`Unit`] does not hold, so neither it nor a save carries them
/// twice (ADR-0047). Every caller has every slot; a slot it lacks reads as a blank body.
pub(crate) fn spawn<'a>(
    content: &ContentDb,
    u: &Unit,
    member: impl Fn(u8) -> Option<(&'a str, &'a CharacterLook, Vec<(String, Rarity)>)>,
) -> UnitSpawn {
    let (index, source, name, visual, abilities) = match u.source {
        UnitSource::Hero { slot, spec } => {
            let (name, look, abilities) = member(slot).map_or_else(
                || (String::new(), CharacterLook::default(), Vec::new()),
                |(name, look, abilities)| (name.to_owned(), look.clone(), abilities),
            );
            let source = content.table().id_of(spec).to_owned();
            (slot, source, name, UnitVisual::Character(look), abilities)
        }
        UnitSource::Creature { creature, index } => {
            let def = content.get(creature);
            let visual = UnitVisual::Creature {
                display_id: def.display.display_id,
                held: def.display.held.clone(),
            };
            let source = content.table().id_of(creature).to_owned();
            (index, source, def.name.clone(), visual, Vec::new())
        }
    };
    UnitSpawn {
        unit: u.id,
        team: u.team,
        row: u.row,
        index,
        source,
        name,
        visual,
        level: u.level,
        hp: u.hp,
        hp_max: u.hp_max(),
        resource: u.resource_kind,
        resource_now: u.resource,
        resource_max: u.stats.resource_max,
        abilities,
    }
}

/// Test members know their whole spec pool at Common: combat behaves as it
/// did before issue #68 (every kit ability usable, factor 10000).
#[cfg(test)]
pub(crate) fn full_pool(content: &ContentDb, spec: SpecKey) -> Vec<(AbilityKey, Rarity)> {
    content
        .get(spec)
        .kit
        .iter()
        .filter_map(|a| content.key(a))
        .map(|a| (a, Rarity::Common))
        .collect()
}
