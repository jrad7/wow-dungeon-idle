//! `snapshot().combat` against the event log (spec 03 §7.1, spec 10 §3.6).
//! Tags: SIM-050, SIM-054, PRES-023, PRES-040.
//!
//! A front end draws a fight from events and from this view, and a skip or a
//! loaded save must land on the same frames, so the two must agree. The test
//! folds a run's events the way a HUD would and compares at every tick.
//!
//! One thing the log does not say: an aura with a stat modifier resizes its
//! holder's pools (`auras::recompose`, `[COMBAT-002]`) with no event of their
//! own, so `hp_max`, `resource_max`, and the HP and resource they carry along
//! are read from the view for that unit on that tick, as `[PRES-040]` allows
//! ("from events or `snapshot()`"). Nothing else is, so a pool that moves with
//! no such aura event fails here.

use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::abilities::Modifier;
use idle_content::common::Faction;
use idle_content::id::{DungeonId, ModifierId, kind};
use idle_sim::harness::{HarnessParty, start_run};
use idle_sim::save::{Style, decode, encode};
use idle_sim::snapshot::{CombatUnitView, CombatView, UnitStatus};
use idle_sim::state::UnitId;
use idle_sim::{Command, Event, EventKind, Game, Tick};
use proptest::prelude::*;

const RFC: &str = "dungeon:ragefire_chasm";

/// Every dungeon in content, in ladder (`tier`) order.
fn dungeons() -> Vec<&'static str> {
    static IDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    IDS.get_or_init(|| {
        let db = content();
        let mut ds: Vec<_> = db
            .table::<kind::Dungeon>()
            .iter()
            .map(|(_, d)| (d.tier, d.id.as_str().to_owned()))
            .collect();
        ds.sort();
        ds.into_iter()
            .map(|(_, id)| &*Box::leak(id.into_boxed_str()))
            .collect()
    })
    .clone()
}

fn content() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base");
        Arc::new(idle_content::load_dir(dir).expect("content/base loads"))
    })
    .clone()
}

/// One unit's frame as the events describe it.
#[derive(Clone, Debug, PartialEq)]
struct Frame {
    hp: u32,
    hp_max: u32,
    resource: u32,
    resource_max: u32,
    status: UnitStatus,
    cast: Option<(String, Vec<UnitId>, Tick)>,
    /// `(aura, stacks, until)` in application order.
    auras: Vec<(String, u8, Option<Tick>)>,
}

impl Frame {
    /// The same fields read off the view.
    fn of(u: &CombatUnitView) -> Frame {
        Frame {
            hp: u.spawn.hp,
            hp_max: u.spawn.hp_max,
            resource: u.spawn.resource_now,
            resource_max: u.spawn.resource_max,
            status: u.status,
            cast: u
                .cast
                .as_ref()
                .map(|c| (c.ability.clone(), c.targets.clone(), c.ends_at)),
            auras: u
                .auras
                .iter()
                .map(|a| (a.aura.clone(), a.stacks, a.until))
                .collect(),
        }
    }
}

/// What a front end knows from the log alone.
#[derive(Default)]
struct Fold {
    frames: Vec<Frame>,
    fighting: bool,
    pack: Option<String>,
    started: Tick,
    /// Units whose stat-modifying auras changed since the last compare.
    restat: Vec<UnitId>,
    tally: Tally,
}

/// How much of the log a run exercised, so a test cannot pass on nothing.
#[derive(Clone, Copy, Debug, Default)]
struct Tally {
    fights: u32,
    ticks: u32,
    casts: u32,
    auras: u32,
    deaths: u32,
    raises: u32,
    saves: u32,
    restats: u32,
}

impl Fold {
    fn frame(&mut self, unit: UnitId) -> &mut Frame {
        &mut self.frames[unit.0 as usize]
    }

    /// Notes `unit` if `aura` moves stats.
    fn aura_changed(&mut self, content: &ContentDb, unit: UnitId, aura: &str) {
        let table = content.table::<kind::Aura>();
        let key = table.key_str(aura).expect("the aura is in content");
        let moves_stats = content
            .get(key)
            .modifiers
            .iter()
            .any(|m| matches!(m, Modifier::StatAdd { .. } | Modifier::StatMult { .. }));
        if moves_stats {
            self.restat.push(unit);
        }
    }

    /// Takes the pools the log does not give from the view (see the top).
    fn read_pools(&mut self, view: Option<&CombatView>) {
        let Some(view) = view else {
            self.restat.clear();
            return;
        };
        for id in std::mem::take(&mut self.restat) {
            let (u, f) = (&view.units[id.0 as usize], &mut self.frames[id.0 as usize]);
            f.hp = u.spawn.hp;
            f.hp_max = u.spawn.hp_max;
            f.resource = u.spawn.resource_now;
            f.resource_max = u.spawn.resource_max;
            self.tally.restats += 1;
        }
    }

    fn apply(&mut self, content: &ContentDb, event: &Event) {
        match &event.kind {
            EventKind::CombatStarted { pack, units, .. } => {
                self.tally.fights += 1;
                self.fighting = true;
                // A preparation fight's view names no pack (spec 06 §3.11).
                self.pack = (!pack.is_empty()).then(|| pack.clone());
                self.started = event.tick;
                let def = content
                    .table::<kind::Pack>()
                    .iter()
                    .map(|(_, p)| p)
                    .find(|p| p.id.as_str() == pack);
                // A preparation fight (spec 06 §3.11) has no pack and no enemy.
                assert!(def.is_some() || pack.is_empty(), "the pack is in content");
                self.frames = units
                    .iter()
                    .map(|s| Frame {
                        hp: s.hp,
                        hp_max: s.hp_max,
                        resource: s.resource_now,
                        resource_max: s.resource_max,
                        status: if s.hp == 0 {
                            UnitStatus::Dead
                        } else if s.team == idle_sim::state::Team::Enemy
                            && def.is_some_and(|d| d.units[usize::from(s.index)].inactive_at_start)
                        {
                            UnitStatus::Inactive
                        } else {
                            UnitStatus::Active
                        },
                        cast: None,
                        auras: Vec::new(),
                    })
                    .collect();
            }
            EventKind::CombatEnded { .. } => self.fighting = false,
            _ if !self.fighting => {}
            EventKind::Damage { target, hp, .. } | EventKind::Heal { target, hp, .. } => {
                self.frame(*target).hp = *hp;
            }
            EventKind::HpRegen { unit, hp, .. } => self.frame(*unit).hp = *hp,
            EventKind::ResourceChanged { unit, now, .. } => self.frame(*unit).resource = *now,
            EventKind::CastStarted {
                unit,
                ability,
                targets,
                ends_at,
            } => {
                self.tally.casts += 1;
                self.frame(*unit).cast = Some((ability.clone(), targets.clone(), *ends_at));
            }
            EventKind::AbilityUsed { unit, .. } | EventKind::CastInterrupted { unit } => {
                self.frame(*unit).cast = None;
            }
            EventKind::UnitDied { unit, .. } => {
                self.tally.deaths += 1;
                let f = self.frame(*unit);
                f.status = UnitStatus::Dead;
                f.cast = None;
            }
            EventKind::UnitFled { unit } => {
                let f = self.frame(*unit);
                f.status = UnitStatus::Fled;
                f.cast = None;
            }
            EventKind::UnitActivated { unit } => self.frame(*unit).status = UnitStatus::Active,
            EventKind::UnitResurrected { unit, hp } => {
                self.tally.raises += 1;
                let f = self.frame(*unit);
                f.hp = *hp;
                f.status = UnitStatus::Active;
            }
            EventKind::AuraApplied {
                target,
                aura,
                stacks,
                until,
                ..
            } => {
                self.tally.auras += 1;
                self.aura_changed(content, *target, aura);
                let f = self.frame(*target);
                f.auras.retain(|(a, ..)| a != aura);
                f.auras.push((aura.clone(), *stacks, *until));
            }
            EventKind::AuraRefreshed {
                target,
                aura,
                stacks,
                until,
                ..
            } => {
                self.aura_changed(content, *target, aura);
                let f = self.frame(*target);
                let held = f.auras.iter_mut().find(|(a, ..)| a == aura);
                let held = held.expect("a refresh of an aura the log announced");
                (held.1, held.2) = (*stacks, *until);
            }
            EventKind::AuraRemoved { target, aura } | EventKind::AuraExpired { target, aura } => {
                self.aura_changed(content, *target, aura);
                self.frame(*target).auras.retain(|(a, ..)| a != aura);
            }
            _ => {}
        }
    }
}

/// `[PRES-040]`: the bar has no value on any event, so what the log says of it
/// is checked here: it fills, never past full, and falls only with an event.
fn check_bars(prev: Option<&CombatView>, now: &CombatView, events: &[Event]) {
    for (i, u) in now.units.iter().enumerate() {
        let id = u.spawn.unit;
        assert!(u.atb <= now.atb_full, "{id:?} over full");
        if u.cast.is_some() {
            assert_eq!(u.atb, 0, "{id:?} casts with a bar");
        }
        let names = |e: &&Event| match &e.kind {
            EventKind::AbilityUsed { unit, .. }
            | EventKind::CastStarted { unit, .. }
            | EventKind::CastInterrupted { unit }
            | EventKind::UnitDied { unit, .. }
            | EventKind::UnitResurrected { unit, .. } => *unit == id,
            _ => false,
        };
        let acted = events.iter().any(|e| names(&e));
        let filled = events
            .iter()
            .any(|e| matches!(e.kind, EventKind::AtbFilled { unit } if unit == id));
        if filled && !acted {
            assert_eq!(u.atb, now.atb_full, "{id:?} announced full");
        }
        if let Some(before) = prev.filter(|p| p.started == now.started) {
            assert!(
                acted || u.atb >= before.units[i].atb,
                "{id:?}'s bar fell with no event"
            );
        }
    }
}

fn assert_agrees(content: &ContentDb, fold: &Fold, view: Option<&CombatView>, tick: Tick) {
    assert_eq!(fold.fighting, view.is_some(), "tick {tick:?}: in a fight?");
    let Some(view) = view else { return };
    assert_eq!(view.pack, fold.pack, "tick {tick:?}");
    assert_eq!(view.started, fold.started, "tick {tick:?}");
    assert_eq!(view.atb_full, content.tuning().combat.atb_full);
    let frames: Vec<Frame> = view.units.iter().map(Frame::of).collect();
    assert_eq!(frames, fold.frames, "tick {tick:?}");
}

/// Plays one run to its summary, comparing at every tick and round-tripping
/// a save every `save_every` ticks of a fight.
fn check_run(
    seed: u64,
    dungeon: &str,
    level: u8,
    modifier: Option<&str>,
    save_every: u32,
) -> Tally {
    let content = content();
    let mut game = Game::new(content.clone(), seed);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let party = HarnessParty {
        faction: Faction::Horde,
        level,
        specs: Vec::new(),
        gear: "starter".into(),
    };
    let dungeon = DungeonId::new(dungeon).unwrap();
    let modifier = modifier.map(|m| ModifierId::new(m).unwrap());
    start_run(&mut game, &dungeon, &party, modifier.as_ref()).unwrap();

    let mut fold = Fold::default();
    let mut prev: Option<CombatView> = None;
    let mut fight_tick = 0;
    for _ in 0..200_000 {
        game.tick();
        let events = game.drain_events();
        for e in &events {
            fold.apply(&content, e);
        }
        let snap = game.snapshot();
        fold.read_pools(snap.combat.as_ref());
        assert_agrees(&content, &fold, snap.combat.as_ref(), game.now());
        if let Some(view) = &snap.combat {
            fold.tally.ticks += 1;
            check_bars(prev.as_ref(), view, &events);
            fight_tick += 1;
            if fight_tick % save_every == 0 {
                fold.tally.saves += 1;
                // Done (4.0.2): a save encoded mid-fight, decoded, gives an
                // equal view; `CombatStarted` will not come again.
                let bytes = encode(&game, 0, 0, Style::Compact);
                let loaded = decode(content.clone(), &bytes).expect("decodes");
                assert_eq!(loaded.game.snapshot().combat, snap.combat);
            }
        }
        prev = snap.combat;
        if events
            .iter()
            .any(|e| matches!(e.kind, EventKind::RunFinished { .. }))
        {
            return fold.tally;
        }
    }
    panic!("seed {seed} never finished {dungeon:?}");
}

// [PRES-040] [PRES-023] [SIM-050] every frame value the log gives equals the
// view at every tick of a run of each dungeon in content, and the runs between
// them use every kind of change the fold reads.
#[test]
fn the_view_equals_the_folded_events_in_every_dungeon() {
    let mut total = Tally::default();
    for dungeon in dungeons() {
        let t = check_run(1, dungeon, 20, None, 53);
        assert!(t.fights > 0, "{dungeon}: {t:?}");
        total.fights += t.fights;
        total.ticks += t.ticks;
        total.casts += t.casts;
        total.auras += t.auras;
        total.deaths += t.deaths;
        total.saves += t.saves;
        total.restats += t.restats;
    }
    println!("{total:?}");
    assert!(total.casts > 0 && total.auras > 0 && total.deaths > 0 && total.saves > 0);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    // [PRES-040] [PRES-023] any seed, any party strength (so wipes and
    // raises), and each run modifier, whose auras carry across fights.
    #[test]
    fn the_view_equals_the_folded_events_for_any_run(
        seed in any::<u64>(),
        dungeon in prop::sample::select(dungeons()),
        level in 10u8..=25,
        modifier in prop::sample::select(&[
            None,
            Some("modifier:bolstering"),
            Some("modifier:fortified"),
            Some("modifier:tyrannical"),
            Some("modifier:hasty"),
            Some("modifier:no_resurrection"),
            Some("modifier:venomous"),
            Some("modifier:enraged_final_boss"),
        ][..]),
    ) {
        check_run(seed, dungeon, level, modifier, 211);
    }
}

// [SIM-054] building the view changes nothing, mid-fight.
#[test]
fn a_mid_fight_snapshot_changes_nothing() {
    let content = content();
    let mut game = Game::new(content, 1);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let party = HarnessParty {
        faction: Faction::Horde,
        level: 15,
        specs: Vec::new(),
        gear: "starter".into(),
    };
    let rfc = DungeonId::new(RFC).unwrap();
    start_run(&mut game, &rfc, &party, None).unwrap();
    // A pack fight, not the run's preparation (spec 06 §3.11).
    while game.snapshot().combat.is_none_or(|c| c.pack.is_none()) {
        game.tick();
    }
    let before = game.state_hash();
    let first = game.snapshot();
    assert_eq!(game.state_hash(), before);
    assert_eq!(game.snapshot(), first);
    assert!(first.combat.expect("in a fight").units.len() >= 6);
}

// [PRES-040] party units carry their hero's XP from the run, enemies none, and the walk's vitals
// agree with the fight for the same slot. Checked in the second fight, after the first's XP.
#[test]
fn party_units_carry_their_xp() {
    let content = content();
    let progression = content.tuning().progression.clone();
    let mut game = Game::new(content, 7);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let party = HarnessParty {
        faction: Faction::Horde,
        level: 12,
        specs: Vec::new(),
        gear: "starter".into(),
    };
    let rfc = DungeonId::new(RFC).unwrap();
    start_run(&mut game, &rfc, &party, None).unwrap();
    let mut fights = 0;
    let mut in_fight = false;
    let mut checked = 0;
    let mut gained = false;
    for _ in 0..200_000 {
        game.tick();
        let snap = game.snapshot();
        // Pack fights: the run's preparation (spec 06 §3.11) gains no XP.
        let now = snap.combat.as_ref().is_some_and(|c| c.pack.is_some());
        if now && !in_fight {
            fights += 1;
        }
        in_fight = now;
        let (Some(combat), Some(run)) = (snap.combat.as_ref(), snap.run.as_ref()) else {
            continue;
        };
        if fights < 2 {
            continue;
        }
        // Each slot's hero, (level, xp): a guild hero from the roster, a random from `randoms`.
        let mut randoms = run.randoms.iter();
        let members: Vec<(u8, u64)> = run
            .party
            .iter()
            .map(|m| match m.hero {
                Some(id) => snap
                    .roster
                    .iter()
                    .find(|h| h.id == id)
                    .map(|h| (h.level, h.xp))
                    .expect("a guild hero is on the roster"),
                None => randoms.next().map(|h| (h.level, h.xp)).expect("a random"),
            })
            .collect();
        let mut party_units = 0;
        for u in &combat.units {
            if u.spawn.team != idle_sim::state::Team::Party {
                assert_eq!(u.xp, None, "enemy {:?}", u.spawn.unit);
                continue;
            }
            party_units += 1;
            let slot = usize::from(u.spawn.index);
            let (level, hero_xp) = members[slot];
            let xp = u.xp.expect("a party unit has XP");
            let next = if level >= progression.level_cap {
                0
            } else {
                u64::from(progression.xp_to_next[usize::from(level - 1)])
            };
            assert_eq!(xp.next, next);
            assert_eq!(xp.xp, if next == 0 { 0 } else { hero_xp });
            gained |= hero_xp > 0;
            let vitals = run.vitals.iter().find(|v| usize::from(v.slot) == slot);
            assert_eq!(vitals.map(|v| v.xp), Some(xp), "slot {slot}");
        }
        assert_eq!(party_units, members.len());
        checked += 1;
        if checked > 50 {
            break;
        }
    }
    assert!(checked > 0, "never reached a second fight");
    assert!(gained, "the first fight gave XP");
}
