//! `Game::check_invariants` and `Game::check_step` (spec 12 §3.2,
//! `[TEST-010]`): the rules the property tests check after every command
//! and tick. Compiled in tests and behind the `sim-debug` feature; reads
//! the state, changes nothing.
//!
//! [`check`] covers the rows that are a property of one state: INV-HP,
//! INV-ATB, INV-RES, INV-THREAT, INV-TERMINATE, INV-PARTY5, INV-IDS (ids
//! below their counters, no item or hero held twice), INV-AURA and
//! INV-CHOICE. [`check_step`] covers the rows that need the step: INV-IDS
//! across it (counters never go back, an id that leaves the state never
//! comes back, a new run or pending choice has a new id), INV-EVENT-REF
//! (every id in the step's events) and INV-ROLL (each `LootRolled`).
//! INV-PAUSE is asserted by `tests/prop_commands.rs`; INV-NOFLOAT is the static lint
//! fence (`just lint-fence`).

use std::collections::BTreeSet;

use idle_content::ContentDb;
use idle_content::abilities::AuraScope;
use idle_content::id::AuraId;

use crate::combat::threat::ThreatTable;
use crate::combat::unit::{Combat, Team, UnitState};
use crate::events::{Event, EventKind, LootRollChoice, LootSource};
use crate::state::{
    ChoiceContext, ChoiceId, GameState, Hero, HeroId, HubOffer, IdCounters, ItemInstanceId, RunId,
    RunOffer, RunPhase,
};

/// One broken invariant: its spec 12 §3.2 row id and what was seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub invariant: &'static str,
    pub detail: String,
}

type Out = Vec<Violation>;

fn push(out: &mut Out, invariant: &'static str, detail: String) {
    out.push(Violation { invariant, detail });
}

/// Every violation in `state`, in row order.
pub(crate) fn check(content: &ContentDb, state: &GameState) -> Out {
    let mut out = Vec::new();
    if let Some(combat) = state.run.as_ref().and_then(|r| r.combat.as_ref()) {
        hp(combat, &mut out);
        atb(content, combat, &mut out);
        resource(combat, &mut out);
        threat(combat, &mut out);
    }
    party_vitals(state, &mut out);
    terminate(content, state, &mut out);
    party5(state, &mut out);
    ids(state, &mut out);
    missions(state, &mut out);
    aura(content, state, &mut out);
    choice(state, &mut out);
    out
}

/// INV-HP: `0 <= hp <= hp_max`; `hp == 0` iff `Dead` (a unit at 0 HP is
/// marked `Dead` by `death.resolve` in the same tick).
fn hp(combat: &Combat, out: &mut Out) {
    for u in &combat.units {
        if u.hp > u.hp_max() {
            push(
                out,
                "INV-HP",
                format!("unit {:?} hp {} > max {}", u.id, u.hp, u.hp_max()),
            );
        }
        if (u.hp == 0) != (u.state == UnitState::Dead) {
            push(
                out,
                "INV-HP",
                format!("unit {:?} hp {} in state {:?}", u.id, u.hp, u.state),
            );
        }
    }
}

/// INV-HP for the party between fights (`PartyMember.vitals`, the HP the
/// next fight starts from).
fn party_vitals(state: &GameState, out: &mut Out) {
    let Some(run) = &state.run else {
        return;
    };
    for (slot, m) in run.party.iter().enumerate() {
        let Some(v) = m.vitals else {
            continue;
        };
        if v.hp > v.hp_max || (v.hp == 0) != v.dead {
            push(
                out,
                "INV-HP",
                format!("slot {slot} carries {v:?} between fights"),
            );
        }
    }
}

/// INV-ATB: `0 <= atb <= atb_full`.
fn atb(content: &ContentDb, combat: &Combat, out: &mut Out) {
    let full = content.tuning().combat.atb_full;
    for u in combat.units.iter().filter(|u| u.atb > full) {
        push(
            out,
            "INV-ATB",
            format!("unit {:?} atb {} > {full}", u.id, u.atb),
        );
    }
}

/// INV-RES: `0 <= resource <= resource_max`.
fn resource(combat: &Combat, out: &mut Out) {
    for u in combat
        .units
        .iter()
        .filter(|u| u.resource > u.stats.resource_max)
    {
        push(
            out,
            "INV-RES",
            format!(
                "unit {:?} resource {} > max {}",
                u.id, u.resource, u.stats.resource_max
            ),
        );
    }
}

/// INV-THREAT: no negative value; each row is an enemy's table entry for
/// a party unit, both in the fight and neither dead nor fled (a death or a
/// flee drops the unit's rows in the tick it happens, `[COMBAT-050]`).
fn threat(combat: &Combat, out: &mut Out) {
    let table: &ThreatTable = &combat.threat;
    for (enemy, party, value) in table.entries() {
        let side = |id, team| {
            combat.unit(id).is_some_and(|u| {
                u.team == team && !matches!(u.state, UnitState::Dead | UnitState::Fled)
            })
        };
        if value < 0 || !side(enemy, Team::Enemy) || !side(party, Team::Party) {
            push(
                out,
                "INV-THREAT",
                format!("row ({enemy:?}, {party:?}) = {value}"),
            );
        }
    }
}

/// INV-TERMINATE: a run not yet finished is at most `max_run_ticks` old,
/// and a finished one took at most that long (its `RunRecord`).
fn terminate(content: &ContentDb, state: &GameState, out: &mut Out) {
    let Some(run) = &state.run else {
        return;
    };
    let max = u64::from(content.tuning().run.max_run_ticks);
    let age = match run.phase {
        RunPhase::Finished(_) => state
            .guild
            .as_ref()
            .and_then(|g| g.history.iter().rev().find(|r| r.run == run.id))
            .map_or(0, |r| r.duration_ticks),
        _ => state.tick.since(run.started_tick),
    };
    if age > max {
        push(
            out,
            "INV-TERMINATE",
            format!("run {:?} {:?} after {age} ticks", run.id, run.phase),
        );
    }
}

/// INV-PARTY5: a run has 5 members, and a fight 5 party units.
fn party5(state: &GameState, out: &mut Out) {
    let Some(run) = &state.run else {
        return;
    };
    let units = run
        .combat
        .as_ref()
        .map(|c| c.units.iter().filter(|u| u.team == Team::Party).count());
    if run.party.len() != 5 || units.is_some_and(|n| n != 5) {
        push(
            out,
            "INV-PARTY5",
            format!(
                "{} members, {units:?} party units in the fight",
                run.party.len()
            ),
        );
    }
}

/// The hero and item ids a state holds, sorted. A guild member in a run
/// is the roster hero's copy (`PartyMember.hero`), so its id and items are
/// counted once, from the roster. Sorted `Vec`s rather than sets: this runs
/// on every tick of the property tests.
#[derive(Clone, Debug)]
struct Held {
    heroes: Vec<HeroId>,
    items: Vec<ItemInstanceId>,
}

fn held(state: &GameState) -> Held {
    let mut heroes = Vec::new();
    let mut items = Vec::new();
    let hero = |h: &Hero, heroes: &mut Vec<HeroId>, items: &mut Vec<ItemInstanceId>| {
        heroes.push(h.id);
        items.extend(h.equipment.values().map(|i| i.id));
        items.extend(h.inventory.iter().map(|i| i.id));
    };
    if let Some(g) = &state.guild {
        for h in g.heroes.values() {
            hero(h, &mut heroes, &mut items);
        }
        for c in &g.pending_invites {
            hero(&c.hero, &mut heroes, &mut items);
        }
        items.extend(g.bank.items.iter().map(|i| i.id));
    }
    if let Some(run) = &state.run {
        let guild = state.guild.as_ref();
        for m in &run.party {
            // A guild member's copy, or a random just recruited into the
            // roster from the summary, is the roster hero; a random just
            // queued from this finished run is the queue's candidate (an
            // offline session can end with that summary still up, task 1.8.9).
            // The same id in a run still going, or queued from another run,
            // is an id used twice.
            let finished = matches!(run.phase, RunPhase::Finished(_));
            let elsewhere = guild.is_some_and(|g| {
                g.heroes.contains_key(&m.hero.id)
                    || (finished
                        && g.pending_invites
                            .iter()
                            .any(|c| c.hero.id == m.hero.id && c.source_run == Some(run.id)))
            });
            if !elsewhere {
                hero(&m.hero, &mut heroes, &mut items);
            }
        }
        items.extend(run.loot_bag.iter().map(|i| i.id));
        items.extend(run.loot_rolls.iter().map(|i| i.id));
    }
    heroes.sort_unstable();
    items.sort_unstable();
    Held { heroes, items }
}

/// INV-IDS for one state: every id is below its counter (it was handed out
/// by `IdCounters`, which starts at 1), and no hero or item is held twice.
/// INV-MISSION (spec 07 §3.10, issue #61): every mission hero is on the
/// roster, a hero is on at most one mission, no run party member is busy
/// (`[GUILD-041]`), missions are in id order below the counter.
fn missions(state: &GameState, out: &mut Out) {
    let Some(g) = &state.guild else {
        return;
    };
    let mut seen = BTreeSet::new();
    let mut last = 0;
    for m in &g.missions {
        if m.id.0 == 0 || m.id.0 >= state.ids.next_mission || m.id.0 <= last {
            push(
                out,
                "INV-MISSION",
                format!(
                    "mission id {:?} out of order or not below its counter",
                    m.id
                ),
            );
        }
        last = m.id.0;
        if m.heroes.is_empty() {
            push(
                out,
                "INV-MISSION",
                format!("mission {:?} has no hero", m.id),
            );
        }
        for h in &m.heroes {
            if !g.roster.contains(h) {
                push(
                    out,
                    "INV-MISSION",
                    format!("mission {:?} names {h:?}, not on the roster", m.id),
                );
            }
            if !seen.insert(*h) {
                push(out, "INV-MISSION", format!("hero {h:?} is on two missions"));
            }
        }
    }
    if let Some(run) = &state.run {
        for m in run.party.iter().filter(|m| seen.contains(&m.hero.id)) {
            push(
                out,
                "INV-MISSION",
                format!("party hero {:?} is on a mission", m.hero.id),
            );
        }
    }
}

fn ids(state: &GameState, out: &mut Out) {
    let c = &state.ids;
    let Held { heroes, items } = held(state);
    let mut bad = |what: &str, id: u64, next: u64| {
        if id == 0 || id >= next {
            push(
                out,
                "INV-IDS",
                format!("{what} id {id} not below its counter {next}"),
            );
        }
    };
    for h in &heroes {
        bad("hero", h.0, c.next_hero);
    }
    for i in &items {
        bad("item", i.0, c.next_item);
    }
    if let Some(run) = &state.run {
        bad("run", run.id.0, c.next_run);
    }
    if let Some(ch) = &state.pending_choice {
        bad("choice", ch.id.0, c.next_choice);
    }
    dupes(out, "hero", &heroes);
    dupes(out, "item", &items);
    // `held` counts a guild member's run copy once, from the roster, so a
    // hero in two slots shows only here.
    if let Some(run) = &state.run {
        let mut party: Vec<HeroId> = run.party.iter().map(|m| m.hero.id).collect();
        party.sort_unstable();
        dupes(out, "party hero", &party);
    }
    if let Some(g) = &state.guild {
        let roster: BTreeSet<_> = g.roster.iter().collect();
        if roster.len() != g.roster.len() || g.roster.iter().any(|h| !g.heroes.contains_key(h)) {
            push(
                out,
                "INV-IDS",
                format!("roster {:?} is not a set of guild heroes", g.roster),
            );
        }
    }
}

/// `list` is sorted.
fn dupes<T: Ord + std::fmt::Debug>(out: &mut Out, what: &str, list: &[T]) {
    for w in list.windows(2).filter(|w| w[0] == w[1]) {
        push(out, "INV-IDS", format!("{what} {:?} held twice", w[0]));
    }
}

/// INV-AURA: no aura instance outlives its scope. Combat-scoped auras live
/// only on a fight's units while it lasts: a unit that dies loses them, and
/// so does every unit at `CombatEnded` (spec 04 §3.9); none is kept between
/// fights (`Run.run_auras`, a member's `run_auras` or
/// `carried`). A fight that ended (`CombatEnded`) stays only while the run
/// is `Rewarding` (the reward step reads it and drops it); in any other
/// phase but `InCombat` there is no fight, so after `RunFinished` no unit
/// holds an aura. Run-scoped state otherwise lives on the `Run`, which
/// `AcknowledgeSummary` drops; a roster hero holds no aura state.
fn aura(content: &ContentDb, state: &GameState, out: &mut Out) {
    let Some(run) = &state.run else {
        return;
    };
    let combat_scoped = |id: &AuraId| {
        content
            .by_id(id)
            .is_some_and(|d| d.scope == AuraScope::Combat)
    };
    let kept = run
        .run_auras
        .iter()
        .map(|a| &a.aura)
        .chain(run.party.iter().flat_map(|m| {
            m.run_auras
                .iter()
                .map(|a| &a.aura)
                .chain(m.carried.iter().map(|c| &c.aura))
        }));
    for id in kept.filter(|id| combat_scoped(id)) {
        push(
            out,
            "INV-AURA",
            format!("combat-scoped {id} kept between fights"),
        );
    }
    let Some(combat) = &run.combat else {
        if run.phase == RunPhase::InCombat {
            push(out, "INV-AURA", "InCombat with no fight".to_owned());
        }
        return;
    };
    let live = match combat.result {
        None => run.phase == RunPhase::InCombat,
        Some(_) => run.phase == RunPhase::Rewarding,
    };
    if !live {
        push(
            out,
            "INV-AURA",
            format!(
                "a fight (result {:?}) outlives its end: run {:?}",
                combat.result, run.phase
            ),
        );
    }
    // Death and combat end strip combat-scoped auras (spec 04 §3.9).
    let ended = combat.result.is_some();
    for u in combat
        .units
        .iter()
        .filter(|u| ended || u.state == UnitState::Dead)
    {
        for a in u
            .auras
            .iter()
            .filter(|a| content.get(a.def).scope == AuraScope::Combat)
        {
            push(
                out,
                "INV-AURA",
                format!(
                    "{} unit {:?} keeps combat-scoped {}",
                    if ended { "ended fight's" } else { "dead" },
                    u.id,
                    content.get(a.def).id
                ),
            );
        }
    }
}

/// INV-CHOICE: `RunPhase::AwaitingChoice(id)` and `pending_choice` name
/// the same choice. A run waits on a choice exactly when one is pending
/// and the run has not finished (a summary choice leaves it `Finished`,
/// spec 06 §3.9); the paused tick reads one and `phase()` the other.
fn choice(state: &GameState, out: &mut Out) {
    let pending = state.pending_choice.as_ref().map(|c| c.id);
    let Some(run) = state.run.as_ref() else {
        return;
    };
    let ok = match (&run.phase, pending) {
        (RunPhase::AwaitingChoice(id), Some(p)) => *id == p,
        (RunPhase::AwaitingChoice(_), None) => false,
        (RunPhase::Finished(_), _) | (_, None) => true,
        (_, Some(_)) => false,
    };
    if !ok {
        push(
            out,
            "INV-CHOICE",
            format!("run phase {:?} with pending choice {pending:?}", run.phase),
        );
    }
}

/// What [`check_step`] needs from the state a step started from
/// (`Game::step_start`).
#[derive(Clone, Debug)]
pub struct StepStart {
    ids: IdCounters,
    held: Held,
    choice: Option<ChoiceId>,
    run: Option<RunId>,
    /// The fight's unit count, if one is in progress.
    units: Option<usize>,
}

pub(crate) fn step_start(state: &GameState) -> StepStart {
    StepStart {
        ids: state.ids.clone(),
        held: held(state),
        choice: state.pending_choice.as_ref().map(|c| c.id),
        run: state.run.as_ref().map(|r| r.id),
        units: state
            .run
            .as_ref()
            .and_then(|r| r.combat.as_ref())
            .map(|c| c.units.len()),
    }
}

/// The rows that need a whole step (one command or tick) from `start` to
/// `state`, which emitted `events`, in row order.
pub(crate) fn check_step(start: &StepStart, state: &GameState, events: &[Event]) -> Out {
    let mut out = Vec::new();
    let now = held(state);
    ids_step(start, state, &now, &mut out);
    event_refs(start, state, &now, events, &mut out);
    loot_rolls(events, &mut out);
    out
}

/// INV-ROLL (spec 08 §3.7, `[PROG-054]`, `[PROG-057]`): a `LootRolled`
/// lists only Needs and Greeds; the Need rollers drew if there were any,
/// else the Greed rollers, each `1..=100`, and nobody else drew; the winner
/// is the earliest top roll.
fn loot_rolls(events: &[Event], out: &mut Out) {
    for e in events {
        let (item_instance, rolls, winner) = match &e.kind {
            EventKind::LootRolled {
                item_instance,
                rolls,
                winner,
                ..
            } => (item_instance, rolls, *winner),
            // `[PROG-059]`: the quiet roll follows the same rule, and its
            // hero is the top roller's.
            EventKind::LootAssigned {
                item_instance,
                hero,
                rolls,
                ..
            } => (
                item_instance,
                rolls,
                rolls.iter().find(|r| r.hero == Some(*hero)).map(|r| r.slot),
            ),
            _ => continue,
        };
        let group = if rolls.iter().any(|r| r.choice == LootRollChoice::Need) {
            LootRollChoice::Need
        } else {
            LootRollChoice::Greed
        };
        for r in rolls {
            let ok = match (r.choice, r.roll) {
                (LootRollChoice::Pass, _) => false,
                (c, Some(n)) => c == group && (1..=100).contains(&n),
                (c, None) => c != group,
            };
            if !ok {
                push(
                    out,
                    "INV-ROLL",
                    format!(
                        "item {item_instance:?}: slot {} {:?} rolled {:?}",
                        r.slot, r.choice, r.roll
                    ),
                );
            }
        }
        let top = rolls
            .iter()
            .filter_map(|r| r.roll.map(|n| (n, r.slot)))
            .fold(None::<(u8, u8)>, |b, x| match b {
                Some(b) if b.0 >= x.0 => Some(b),
                _ => Some(x),
            })
            .map(|(_, slot)| slot);
        if winner != top {
            push(
                out,
                "INV-ROLL",
                format!("item {item_instance:?}: winner {winner:?}, top roll {top:?}"),
            );
        }
    }
}

/// INV-IDS across a step: the counters only go up, and an id held now and
/// not at the start was handed out during the step (an id that left the
/// state never comes back).
fn ids_step(start: &StepStart, state: &GameState, now: &Held, out: &mut Out) {
    let (a, b) = (&start.ids, &state.ids);
    if b.next_hero < a.next_hero
        || b.next_item < a.next_item
        || b.next_run < a.next_run
        || b.next_choice < a.next_choice
        || b.next_mission < a.next_mission
    {
        push(
            out,
            "INV-IDS",
            format!("counters went back: {a:?} -> {b:?}"),
        );
    }
    let was = &start.held;
    for h in now
        .heroes
        .iter()
        .filter(|h| h.0 < a.next_hero && was.heroes.binary_search(h).is_err())
    {
        push(out, "INV-IDS", format!("hero {h:?} came back"));
    }
    for i in now
        .items
        .iter()
        .filter(|i| i.0 < a.next_item && was.items.binary_search(i).is_err())
    {
        push(out, "INV-IDS", format!("item {i:?} came back"));
    }
    // A run or pending choice new in this step has an id the step handed out.
    if let Some(r) = state.run.as_ref().map(|r| r.id)
        && start.run != Some(r)
        && !(a.next_run..b.next_run).contains(&r.0)
    {
        push(out, "INV-IDS", format!("run {r:?} reused"));
    }
    if let Some(c) = state.pending_choice.as_ref().map(|c| c.id)
        && start.choice != Some(c)
        && !(a.next_choice..b.next_choice).contains(&c.0)
    {
        push(out, "INV-IDS", format!("choice {c:?} reused"));
    }
}

/// The instance ids one event names.
#[derive(Default)]
struct Refs {
    heroes: Vec<HeroId>,
    items: Vec<ItemInstanceId>,
    choices: Vec<ChoiceId>,
    units: Vec<crate::state::UnitId>,
    /// Ids a retrospective event names ([`EventKind::OfflineSimulated`]): they
    /// only have to have been handed out, since overflow or a run's end may
    /// have taken them since.
    past_heroes: Vec<HeroId>,
    past_items: Vec<ItemInstanceId>,
}

fn refs(kind: &EventKind) -> Refs {
    let mut r = Refs::default();
    match kind {
        EventKind::ChoiceRequested { choice } => {
            r.choices.push(choice.id);
            match &choice.context {
                Some(ChoiceContext::TalentPick { hero, .. }) => r.heroes.push(*hero),
                Some(ChoiceContext::LootRoll { item_instance, .. }) => {
                    r.items.push(*item_instance);
                }
                None => {}
            }
        }
        EventKind::ChoiceResolved { choice, .. }
        | EventKind::ChoiceWithdrawn { choice }
        | EventKind::BoonOffered { choice, .. } => {
            r.choices.push(*choice);
        }
        EventKind::RunStarted { party, .. } => r.heroes.extend(party.iter().filter_map(|p| p.hero)),
        EventKind::RunFinished { summary, .. } => {
            r.heroes.extend(summary.party.iter().filter_map(|p| p.hero));
            r.heroes.extend(summary.recruited);
        }
        EventKind::HeroCreated { hero, .. }
        | EventKind::TraitGained { hero, .. }
        | EventKind::HeroRecruited { hero, .. }
        | EventKind::CandidateQueued { hero, .. }
        | EventKind::CandidateDropped { hero, .. }
        | EventKind::TalentPicked { hero, .. }
        | EventKind::AbilityUpgraded { hero, .. } => r.heroes.push(*hero),
        EventKind::HeroDismissed { hero, items } => {
            r.heroes.push(*hero);
            r.items.extend(items);
        }
        EventKind::OfflineSimulated { report } => {
            r.heroes.extend(report.heroes.iter().map(|h| h.hero));
            r.past_heroes.extend(&report.candidates_queued);
            r.past_items.extend(&report.loot);
        }
        EventKind::InviteOffered { candidates, .. } => r.heroes.extend(candidates),
        EventKind::MissionBoardRefreshed { .. } => {}
        EventKind::MissionStarted { heroes, .. } | EventKind::MissionRecalled { heroes, .. } => {
            r.heroes.extend(heroes);
        }
        EventKind::MissionFinished {
            heroes,
            items,
            recruit,
            ..
        } => {
            r.heroes.extend(heroes);
            r.items.extend(items);
            r.heroes.extend(*recruit);
        }
        EventKind::XpGained { hero, .. }
        | EventKind::TalentTierUnlocked { hero, .. }
        | EventKind::AbilityLearned { hero, .. }
        | EventKind::PartyHpChanged { hero, .. } => r.heroes.extend(*hero),
        EventKind::CombatStarted { units, .. } => r.units.extend(units.iter().map(|u| u.unit)),
        EventKind::AtbFilled { unit }
        | EventKind::CooldownStarted { unit, .. }
        | EventKind::HpRegen { unit, .. }
        | EventKind::ResourceChanged { unit, .. }
        | EventKind::CastInterrupted { unit }
        | EventKind::UnitFled { unit }
        | EventKind::UnitResurrected { unit, .. }
        | EventKind::UnitActivated { unit }
        | EventKind::AuraRemoved { target: unit, .. }
        | EventKind::AuraExpired { target: unit, .. } => r.units.push(*unit),
        EventKind::CastStarted { unit, targets, .. }
        | EventKind::AbilityUsed { unit, targets, .. } => {
            r.units.push(*unit);
            r.units.extend(targets);
        }
        EventKind::Damage { source, target, .. }
        | EventKind::Heal { source, target, .. }
        | EventKind::ThreatChanged {
            unit: source,
            target,
            ..
        } => r.units.extend([*source, *target]),
        EventKind::AuraApplied { target, source, .. }
        | EventKind::AuraRefreshed { target, source, .. } => {
            r.units.push(*target);
            r.units.extend(*source);
        }
        EventKind::UnitDied { unit, killer } => {
            r.units.push(*unit);
            r.units.extend(*killer);
        }
        EventKind::CombatEnded { totals, .. } => r.units.extend(totals.iter().map(|t| t.unit)),
        EventKind::LootDropped {
            item_instance,
            from,
            ..
        } => {
            r.items.push(*item_instance);
            if let LootSource::Kill { unit, .. } = from {
                r.units.push(*unit);
            }
        }
        EventKind::LootRollsHeld { items } => r.items.extend(items),
        EventKind::LootRolled {
            item_instance,
            rolls,
            assigned,
            ..
        } => {
            r.items.push(*item_instance);
            r.heroes.extend(rolls.iter().filter_map(|x| x.hero));
            r.heroes.extend(*assigned);
        }
        EventKind::LootAssigned {
            item_instance,
            hero,
            rolls,
            ..
        } => {
            r.items.push(*item_instance);
            r.heroes.push(*hero);
            r.heroes.extend(rolls.iter().filter_map(|x| x.hero));
        }
        EventKind::ConsumableUsed { from, .. } => {
            if let LootSource::Kill { unit, .. } = from {
                r.units.push(*unit);
            }
        }
        EventKind::ItemEquipped { hero, item, .. }
        | EventKind::ItemUnequipped { hero, item, .. } => {
            r.heroes.push(*hero);
            r.items.push(*item);
        }
        EventKind::ItemSold { item, .. } | EventKind::ItemDestroyed { item } => r.items.push(*item),
        EventKind::ItemRanked {
            hero,
            item,
            consumed,
            ..
        } => {
            r.heroes.push(*hero);
            r.items.push(*item);
            r.items.extend(consumed);
        }
        EventKind::ItemBought { .. }
        | EventKind::SegmentEntered { .. }
        | EventKind::WalkProgress { .. }
        | EventKind::NodeReached { .. }
        | EventKind::DungeonCleared { .. }
        | EventKind::ModifierUnlocked { .. }
        | EventKind::DungeonUnlocked { .. }
        | EventKind::GuildXpGained { .. }
        | EventKind::GuildLevelUp { .. }
        | EventKind::GuildRenamed { .. }
        | EventKind::SettingChanged { .. }
        | EventKind::GoldGained { .. }
        | EventKind::GoldSpent { .. }
        | EventKind::BoonTaken { .. }
        | EventKind::RunAuraApplied { .. }
        | EventKind::EventTriggered { .. }
        | EventKind::EventResolved { .. } => {}
        #[cfg(feature = "sim-trace")]
        EventKind::Trace { .. } => {}
    }
    r
}

/// INV-EVENT-REF, read at the end of the step (the events carry no state):
/// a hero, item or choice id existed at emission if the step's start or
/// end state holds it (a pending choice, `Run.offer`, `Guild.offer` count)
/// or the step handed it out (between the counters at start and end). A
/// unit id names a unit of the fight in progress: the start state's, or
/// the one the step's last `CombatStarted` before the event spawned (ids
/// `0..n`, `[COMBAT-020]`); a fight's ids stay valid after its
/// `CombatEnded` for the reward step's `LootDropped`. `CombatStarted` is
/// a fight's first event (spec 04 §3.11, task 1.4.8), so no event may name
/// a unit of a fight not yet announced. `OfflineSimulated` looks back over a
/// session, so its queued candidates and loot only need an id handed out by
/// the step's end (`Refs::past_heroes`). A window must begin before the events
/// it is given: an undrained `ChoiceWithdrawn` fires in one opened after
/// `OfflineSession::start`.
fn event_refs(start: &StepStart, state: &GameState, now: &Held, events: &[Event], out: &mut Out) {
    let (a, b) = (&start.ids, &state.ids);
    let offered = offered_heroes(state);
    let hero_ok = |h: HeroId| {
        start.held.heroes.binary_search(&h).is_ok()
            || now.heroes.binary_search(&h).is_ok()
            || offered.contains(&h)
            || (a.next_hero..b.next_hero).contains(&h.0)
    };
    let item_ok = |i: ItemInstanceId| {
        start.held.items.binary_search(&i).is_ok()
            || now.items.binary_search(&i).is_ok()
            || (a.next_item..b.next_item).contains(&i.0)
    };
    let pending = state.pending_choice.as_ref().map(|c| c.id);
    let choice_ok = |c: ChoiceId| {
        start.choice == Some(c)
            || pending == Some(c)
            || (a.next_choice..b.next_choice).contains(&c.0)
    };
    let mut units = start.units;
    for e in events {
        if let EventKind::CombatStarted { units: spawns, .. } = &e.kind {
            let ordered = spawns
                .iter()
                .enumerate()
                .all(|(i, s)| usize::try_from(s.unit.0).is_ok_and(|u| u == i));
            if !ordered {
                push(out, "INV-EVENT-REF", format!("{e:?}: spawn ids not 0..n"));
            }
            units = Some(spawns.len());
        }
        let r = refs(&e.kind);
        let bad = r.heroes.iter().any(|&h| !hero_ok(h))
            || r.items.iter().any(|&i| !item_ok(i))
            || r.choices.iter().any(|&c| !choice_ok(c))
            || r.past_heroes
                .iter()
                .any(|h| !(1..b.next_hero).contains(&h.0))
            || r.past_items
                .iter()
                .any(|i| !(1..b.next_item).contains(&i.0))
            || r.units.iter().any(|u| {
                let fits = |n: usize| usize::try_from(u.0).is_ok_and(|u| u < n);
                !units.is_some_and(fits)
            });
        if bad {
            push(
                out,
                "INV-EVENT-REF",
                format!("{e:?} names an id the state does not hold"),
            );
        }
    }
}

/// Heroes an offer names outside the held lists (a hub `StarterTrait` or
/// `OfflineRecruit`, a run-end `TalentPick`): all held already, but listed
/// so a reading change there shows up here.
fn offered_heroes(state: &GameState) -> BTreeSet<HeroId> {
    let mut set = BTreeSet::new();
    if let Some(offer) = state.guild.as_ref().and_then(|g| g.offer.as_ref()) {
        set.insert(match offer {
            HubOffer::StarterTrait { hero, .. } | HubOffer::OfflineRecruit { hero } => *hero,
        });
    }
    if let Some(RunOffer::Talent { hero, .. }) = state.run.as_ref().and_then(|r| r.offer.as_ref()) {
        set.insert(*hero);
    }
    set
}

#[cfg(test)]
mod tests;
