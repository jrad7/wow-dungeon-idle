//! The fight, read from the calls it makes on `RecordingRenderer` (spec 12 §3.8). First the goldens' real
//! fights, event by event with no Bevy (spec 10 §3.6, `[PRES-023]`), then the real app. `scene::combat`'s own
//! tests hold the rows, the swirl and the odd cases to their numbers.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use idle_app::player::skip::{Control, Skip};
use idle_app::render::ActiveRenderer;
use idle_app::scene::combat::FightScene;
use idle_app::scene::walk::{WalkPath, WalkScene, segment_spans};
use idle_app::scene::{CurrentFight, CurrentWalk, Swirl};
use idle_app::screens::Intent;
use idle_app::tables::anim::{self, Hands, Weapons};
use idle_app::tables::fx::Visuals;
use idle_app::{AppConfig, AppState, RunState, Session};
use idle_content::ContentDb;
use idle_content::id::DungeonId;
use idle_render::{
    AnimationId, DungeonPath, FxHandle, ModelHandle, RecordingRenderer, RenderCall, RenderLog,
    Renderer, SpellVisualRef,
};
use idle_render_stub::StubRenderer;
use idle_sim::events::UnitSpawn;
use idle_sim::replay::{self, Script};
use idle_sim::snapshot::UnitStatus;
use idle_sim::state::{Team, UnitId};
use idle_sim::{Command, EventKind, Game};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn content() -> Arc<ContentDb> {
    Arc::new(idle_content::load_dir(root().join("../../content/base")).expect("the base pack"))
}

fn script(name: &str) -> Script {
    let path = root().join(format!("../idle-sim/tests/golden/{name}.json"));
    serde_json::from_str(&fs::read_to_string(path).expect("a golden")).expect("a script")
}

const GOLDENS: [&str; 8] = [
    "dm_seed2",
    "dm_seed8",
    "rfc_seed1",
    "rfc_seed6",
    "rfc_seed10",
    "wc_seed1",
    "wc_seed3",
    "rfc_invite_seed1",
];

/// Which renderer a run plays on: the recorder, whose calls the steps keep, or the stub's port, with no
/// Bevy, which keeps only its own count of what is live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    Recording,
    Stub,
}

/// The scene as the app would have it, for one run.
struct Stage {
    walk: WalkScene,
    fight: FightScene,
    renderer: Box<dyn Renderer>,
    log: RenderLog,
}

impl Stage {
    fn new(content: &ContentDb, game: &Game, on: On) -> Option<Self> {
        let run = game.snapshot().run?;
        let recording = RecordingRenderer::new();
        let log = recording.log();
        let mut renderer: Box<dyn Renderer> = match on {
            On::Recording => Box::new(recording),
            On::Stub => Box::new(StubRenderer::new()),
        };
        let stem = run.dungeon.strip_prefix("dungeon:").unwrap_or(&run.dungeon);
        let file = root().join(format!("../../content/base/dungeons/{stem}/path.json"));
        let file = DungeonPath::parse(&fs::read_to_string(file).expect("a path")).expect("parses");
        let dungeon = content
            .by_id(&DungeonId::new(&run.dungeon).expect("an id"))
            .expect("the dungeon");
        let path = WalkPath::new(file.waypoints.clone());
        let spans = segment_spans(&path, &file.segments, dungeon.segments.len());
        let walk = WalkScene::start(path, spans, &run.party, (0, 0), renderer.as_mut());
        let fight = FightScene::new(
            Weapons::of(content),
            Visuals::of(content),
            file.arena_overrides,
        );
        Some(Self {
            walk,
            fight,
            renderer,
            log,
        })
    }
}

/// One thing the scene did: an event and its calls, or time passing and its calls.
#[derive(Debug)]
struct Step {
    kind: Option<EventKind>,
    calls: Vec<RenderCall>,
    /// As the sim has each unit once this tick is out, in step with the screen as after a skip.
    status: Vec<(UnitId, UnitStatus)>,
    /// After the step: the renderer's live visuals, as diagnostics shows them, and whether a fight is on.
    fx: u32,
    fighting: bool,
}

/// Every step of a golden's first run, a tick of game time between ticks, as if the sim and the screen went
/// together. `cut` is how a skip plays it. Stops at the run's end.
fn play(name: &str, cut: bool) -> Vec<Step> {
    play_on(name, cut, On::Recording)
}

/// As [`play`], on either renderer. On the stub no step has calls.
fn play_on(name: &str, cut: bool, renderer: On) -> Vec<Step> {
    let content = content();
    let mut stage: Option<Stage> = None;
    let mut steps = Vec::new();
    let mut over = false;
    replay::run(&content, &script(name), |game: &mut Game, events| {
        if over {
            return;
        }
        let db = content.as_ref();
        let status: Vec<_> = game.snapshot().combat.map_or_else(Vec::new, |combat| {
            combat
                .units
                .iter()
                .map(|unit| (unit.spawn.unit, unit.status))
                .collect()
        });
        for event in events {
            if stage.is_none() && matches!(event.kind, EventKind::RunStarted { .. }) {
                stage = Stage::new(db, game, renderer);
            }
            let Some(on) = &mut stage else { continue };
            // `len` and `calls_since`, not `calls()`: a copy of the whole log every step was most of the
            // time these tests took (quadratic in a run's length).
            let mark = on.log.len();
            on.walk.on_event(&event.kind, on.renderer.as_mut());
            on.fight
                .on_event(&event.kind, cut, &mut on.walk, db, on.renderer.as_mut());
            let calls = on.log.calls_since(mark);
            steps.push(Step {
                kind: Some(event.kind.clone()),
                calls,
                status: Vec::new(),
                fx: on.renderer.diagnostics().fx,
                fighting: on.fight.fighting(),
            });
            over |= matches!(event.kind, EventKind::RunFinished { .. });
        }
        if let Some(on) = &mut stage {
            let mark = on.log.len();
            on.walk.advance(0.1, on.renderer.as_mut());
            on.fight.advance(0.1, &mut on.walk, on.renderer.as_mut());
            let calls = on.log.calls_since(mark);
            steps.push(Step {
                kind: None,
                calls,
                status,
                fx: on.renderer.diagnostics().fx,
                fighting: on.fight.fighting(),
            });
        }
    });
    assert!(over, "{name} finishes a run");
    steps
}

fn clips(calls: &[RenderCall]) -> Vec<(ModelHandle, AnimationId, bool)> {
    calls
        .iter()
        .filter_map(|call| match call {
            RenderCall::PlayAnimation {
                model,
                anim,
                looped,
            } => Some((*model, *anim, *looped)),
            _ => None,
        })
        .collect()
}

fn enemies_spawned(calls: &[RenderCall]) -> impl Iterator<Item = &RenderCall> {
    calls
        .iter()
        .filter(|call| matches!(call, RenderCall::Spawn { .. }))
}

/// Each unit's body in the fight in progress, as the calls show it, built up step by step. Holds a body to
/// what §3.6 says of each event, so a run over every golden checks every fight they have.
#[derive(Debug, Default)]
struct Watcher {
    /// Handles by unit, for the fight on screen.
    models: BTreeMap<UnitId, ModelHandle>,
    hands: BTreeMap<UnitId, Hands>,
    down: Vec<UnitId>,
    fled: Vec<UnitId>,
    casting: BTreeMap<UnitId, String>,
    fights: u32,
    /// The fight on screen is a run's preparation, which ends with no roar (`[PRES-118]`).
    preparing: bool,
    deaths: u32,
    raises: u32,
    casts: u32,
    swings: u32,
    flinches: u32,
    flees: u32,
}

impl Watcher {
    fn check(
        &mut self,
        kind: &EventKind,
        calls: &[RenderCall],
        content: &ContentDb,
        party: &[ModelHandle],
    ) {
        let played = clips(calls);
        match kind {
            EventKind::CombatStarted { units, prepare, .. } => {
                self.fights += 1;
                self.preparing = *prepare;
                self.models.clear();
                self.hands.clear();
                self.down.clear();
                self.fled.clear();
                self.casting.clear();
                let weapons = Weapons::of(content);
                let mut spawned = enemies_spawned(calls);
                for unit in units {
                    self.hands.insert(unit.unit, weapons.hands(&unit.visual));
                    if unit.team == Team::Enemy {
                        assert!(spawned.next().is_some(), "{unit:?} spawned");
                    }
                }
            }
            EventKind::CastStarted { unit, ability, .. } => {
                self.casts += 1;
                self.casting.insert(*unit, ability.clone());
                let row =
                    anim::of_ability(content, ability).and_then(|(row, _)| anim::cast_loop(row));
                assert_eq!(
                    played.iter().map(|c| (c.1, c.2)).collect::<Vec<_>>(),
                    row.map(|row| (row, true)).into_iter().collect::<Vec<_>>(),
                    "{kind:?}"
                );
            }
            EventKind::AbilityUsed { unit, ability, .. } => {
                if self.down.contains(unit) || self.fled.contains(unit) {
                    assert!(played.is_empty(), "{kind:?}: {played:?}");
                    return;
                }
                if let Some(casting) = self.casting.get(unit) {
                    if casting != ability {
                        assert!(played.is_empty(), "a proc in a cast: {kind:?}");
                        return;
                    }
                    self.casting.remove(unit);
                }
                let hands = self.hands[unit];
                let clip = anim::of_ability(content, ability)
                    .and_then(|(row, school)| anim::one_shot(row, hands, school));
                if let Some(clip) = clip {
                    self.swings += 1;
                    assert_eq!(played.len(), 1, "{kind:?}: {played:?}");
                    assert_eq!((played[0].1, played[0].2), (clip, false), "{kind:?}");
                }
            }
            EventKind::CastInterrupted { unit } => {
                if self.casting.remove(unit).is_some() {
                    assert_eq!(played.len(), 1);
                    assert_eq!((played[0].1, played[0].2), (AnimationId::STAND, true));
                }
            }
            EventKind::Damage {
                target, amount, hp, ..
            } => {
                let flinch = *amount > 0
                    && *hp > 0
                    && !self.down.contains(target)
                    && !self.fled.contains(target)
                    && !self.casting.contains_key(target);
                if flinch {
                    self.flinches += 1;
                    assert_eq!(played.len(), 1, "{kind:?}: {played:?}");
                    assert_eq!(
                        (played[0].1, played[0].2),
                        (AnimationId::COMBAT_WOUND, false)
                    );
                } else {
                    assert!(played.is_empty(), "{kind:?}: {played:?}");
                }
            }
            EventKind::UnitDied { unit, .. } => {
                self.deaths += 1;
                self.down.push(*unit);
                self.casting.remove(unit);
                assert_eq!(played.len(), 1, "{kind:?}: {played:?}");
                assert_eq!((played[0].1, played[0].2), (AnimationId::DEATH, false));
                self.models.insert(*unit, played[0].0);
            }
            EventKind::UnitResurrected { unit, .. } => {
                self.raises += 1;
                self.down.retain(|down| down != unit);
                self.fled.retain(|fled| fled != unit);
                assert_eq!(played.len(), 1, "{kind:?}: {played:?}");
                assert_eq!((played[0].1, played[0].2), (AnimationId::RISE, false));
                if let Some(model) = self.models.get(unit) {
                    assert_eq!(played[0].0, *model, "the same body");
                }
            }
            EventKind::UnitFled { unit } => {
                self.flees += 1;
                self.fled.push(*unit);
                self.casting.remove(unit);
                assert_eq!(played.len(), 1, "{kind:?}: {played:?}");
                assert_eq!((played[0].1, played[0].2), (AnimationId::RUN, true));
                assert!(
                    calls.iter().any(|call| matches!(
                        call,
                        RenderCall::SetPose { tween_secs, .. } if *tween_secs > 0.0
                    )),
                    "{calls:?}"
                );
            }
            EventKind::CombatEnded { victory, .. } => {
                let roars = played
                    .iter()
                    .filter(|c| c.1 == AnimationId::BATTLE_ROAR)
                    .count();
                if *victory && self.preparing {
                    assert_eq!(roars, 0, "no roar after a preparation: {played:?}");
                } else if *victory {
                    let standing = (0u32..5)
                        .filter(|slot| {
                            let unit = UnitId(*slot);
                            !self.down.contains(&unit) && !self.fled.contains(&unit)
                        })
                        .count();
                    assert_eq!(roars, standing, "{played:?}");
                    for (model, anim, looped) in &played {
                        if *anim == AnimationId::BATTLE_ROAR {
                            assert!(party.contains(model));
                            assert!(!*looped);
                        }
                    }
                } else {
                    assert_eq!(roars, 0);
                }
                self.casting.clear();
            }
            _ => {}
        }
    }
}

/// `RecordingRenderer` hands out 1.. in order, and no interior is loaded here: the first five are the party.
fn party_models() -> Vec<ModelHandle> {
    (1..=5).map(ModelHandle).collect()
}

// [PRES-118] Spec 10 §3.6: every fight in every golden makes the calls its events ask for, in step with
// them (no roar after a run's preparation), and
// between them the set shows every clip the task names: casts, swings, flinches, deaths and raises.
// [ABIL-033] Spec 10 §3.6, task 4.3.5's call sequence on every golden: a spell visual only for an
// `AbilityUsed`, never more than its targets, and as content has it for that ability; an aura's visual put
// on by `AuraApplied` or a first `AuraRefreshed` and taken off by its end, once each; and `fx` at 0 in
// diagnostics whenever no fight is on screen, so at the end of every fight.
//
// One test, each golden played once for both: the play is most of the time.
#[test]
fn every_goldens_fights_and_visuals_follow_their_events() {
    let content = content();
    let visuals = Visuals::of(&content);
    let party = party_models();
    let mut watcher = Watcher::default();
    let mut count = VisualCount::default();
    for golden in GOLDENS {
        let steps = play(golden, false);
        for step in &steps {
            if let Some(kind) = &step.kind {
                watcher.check(kind, &step.calls, &content, &party);
            }
        }
        let mut worn: BTreeSet<(UnitId, String)> = BTreeSet::new();
        let mut wore = false;
        let mut was_fighting = false;
        for step in &steps {
            // A fight can follow a fight, which drops the last one's, and unit ids start again.
            if matches!(step.kind, Some(EventKind::CombatStarted { .. })) {
                worn.clear();
            }
            let spawned: Vec<&SpellVisualRef> = step
                .calls
                .iter()
                .filter_map(|call| match call {
                    RenderCall::SpawnSpellVisual { fx, .. } => Some(fx),
                    _ => None,
                })
                .collect();
            let attached: Vec<&SpellVisualRef> = step
                .calls
                .iter()
                .filter_map(|call| match call {
                    RenderCall::AttachAuraVisual { fx, .. } => Some(fx),
                    _ => None,
                })
                .collect();
            let stopped: Vec<FxHandle> = step
                .calls
                .iter()
                .filter_map(|call| match call {
                    RenderCall::StopFx(fx) => Some(*fx),
                    _ => None,
                })
                .collect();
            count.schools += u32::try_from(
                spawned
                    .iter()
                    .chain(&attached)
                    .filter(|fx| fx.school_name().is_some())
                    .count(),
            )
            .expect("few");
            match &step.kind {
                Some(EventKind::AbilityUsed {
                    ability, targets, ..
                }) => {
                    assert!(spawned.len() <= targets.len().max(1), "{step:?}");
                    for fx in &spawned {
                        assert_eq!(Some(*fx), visuals.ability(ability), "{step:?}");
                    }
                    count.flights += u32::try_from(spawned.len()).expect("few");
                }
                Some(
                    EventKind::AuraApplied { target, aura, .. }
                    | EventKind::AuraRefreshed { target, aura, .. },
                ) => {
                    let key = (*target, aura.clone());
                    let wanted = usize::from(step.fighting && !worn.contains(&key));
                    assert_eq!(attached.len(), wanted, "{step:?}");
                    if let Some(fx) = attached.first() {
                        assert_eq!(Some(*fx), visuals.aura(aura));
                        count.worn += 1;
                        wore = true;
                        worn.insert(key);
                    }
                    assert!(spawned.is_empty() && stopped.is_empty(), "{step:?}");
                }
                Some(
                    EventKind::AuraRemoved { target, aura }
                    | EventKind::AuraExpired { target, aura },
                ) => {
                    let had = worn.remove(&(*target, aura.clone()));
                    assert_eq!(stopped.len(), usize::from(had), "{step:?}");
                    count.taken_off += u32::from(had);
                    assert!(spawned.is_empty() && attached.is_empty(), "{step:?}");
                }
                _ => {
                    assert!(spawned.is_empty() && attached.is_empty(), "{step:?}");
                }
            }
            if was_fighting && !step.fighting {
                count.fights += 1;
                worn.clear();
            }
            if !step.fighting {
                assert_eq!(step.fx, 0, "{golden}: no fight, no visual: {step:?}");
            }
            was_fighting = step.fighting;
        }
        assert!(wore, "{golden} wears an aura");
    }
    println!("{watcher:?}");
    assert!(watcher.fights > 100, "{watcher:?}");
    assert!(
        watcher.casts > 0 && watcher.swings > 0 && watcher.flinches > 0,
        "{watcher:?}"
    );
    assert!(watcher.deaths > 0 && watcher.raises > 0, "{watcher:?}");
    println!("{count:?}");
    assert!(count.fights > 100, "{count:?}");
    assert!(
        count.flights > 0 && count.worn > 0 && count.taken_off > 0 && count.schools > 0,
        "{count:?}"
    );
}

// The Done criterion: one golden's fight with a death and a raise, whole, in order. The swirl, the enemy,
// the marks and the wide shot; a body falling and only then standing up; the roar; and the walk given back.
#[test]
fn a_goldens_fight_with_a_death_and_a_raise_in_order() {
    let found = GOLDENS.iter().find_map(|golden| {
        let steps = play(golden, false);
        let raise = steps
            .iter()
            .position(|step| matches!(step.kind, Some(EventKind::UnitResurrected { .. })))?;
        let start = steps[..raise]
            .iter()
            .rposition(|step| matches!(step.kind, Some(EventKind::CombatStarted { .. })))?;
        let end = steps[..raise].iter().rposition(|step| {
            matches!(
                step.kind,
                Some(EventKind::CombatEnded { victory: true, .. })
            )
        });
        Some((*golden, steps, start, raise, end?))
    });
    let (golden, steps, start, raise, end) = found.expect("some golden raises somebody");
    println!("{golden}: start {start}, end {end}, raise {raise}");
    let Some(EventKind::CombatStarted { units, .. }) = &steps[start].kind else {
        panic!("the start");
    };
    let n_enemies = units.iter().filter(|u| u.team == Team::Enemy).count();
    let enemies = units
        .iter()
        .filter(|u| u.team == Team::Enemy)
        .collect::<Vec<&UnitSpawn>>();

    // The start: bodies come out of view, named, and nobody moves yet.
    let calls = &steps[start].calls;
    let names: Vec<_> = calls
        .iter()
        .filter_map(|call| match call {
            RenderCall::Spawn { nameplate, .. } => Some(nameplate.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        enemies.iter().map(|u| u.name.clone()).collect::<Vec<_>>()
    );
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, RenderCall::SetCamera { .. }))
    );
    assert_eq!(
        calls
            .iter()
            .filter(|call| matches!(call, RenderCall::SetVisible { visible: false, .. }))
            .count(),
        n_enemies
    );

    // Under the swirl: the marks and the lens. 0.2 s is two ticks.
    let staged: Vec<_> = steps[start..end]
        .iter()
        .flat_map(|step| &step.calls)
        .collect();
    let camera = staged
        .iter()
        .position(|call| matches!(call, RenderCall::SetCamera { .. }))
        .expect("the wide shot");
    let RenderCall::SetCamera { pose, blend_secs } = staged[camera] else {
        unreachable!();
    };
    assert!((pose.fov_deg - 44.1).abs() < 1e-3);
    assert!(blend_secs.abs() < f32::EPSILON);
    let poses = staged[..camera]
        .iter()
        .filter(|call| matches!(call, RenderCall::SetPose { .. }))
        .count();
    assert_eq!(
        poses,
        units.len(),
        "everyone is on a mark before the camera comes round"
    );

    // A body falls, stays down through the fight's end, and rises after it.
    let raised = match &steps[raise].kind {
        Some(EventKind::UnitResurrected { unit, .. }) => *unit,
        _ => unreachable!(),
    };
    let death = steps[start..raise]
        .iter()
        .rposition(
            |step| matches!(&step.kind, Some(EventKind::UnitDied { unit, .. }) if *unit == raised),
        )
        .expect("it died first")
        + start;
    let body = clips(&steps[death].calls)[0].0;
    assert_eq!(clips(&steps[death].calls)[0].1, AnimationId::DEATH);
    for step in &steps[death + 1..raise] {
        assert!(
            !clips(&step.calls).iter().any(|clip| clip.0 == body),
            "nothing moves a body: {step:?}"
        );
    }
    assert_eq!(
        clips(&steps[raise].calls),
        vec![(body, AnimationId::RISE, false)]
    );

    // Then the walk: the enemy goes, the chase camera comes back, and they run.
    let after: Vec<_> = steps[raise..].iter().flat_map(|step| &step.calls).collect();
    let gone = after
        .iter()
        .position(|call| matches!(call, RenderCall::Despawn(_)))
        .expect("the enemy goes");
    let back = after
        .iter()
        .position(|call| matches!(call, RenderCall::CameraFollowPath { .. }))
        .expect("the camera");
    let runs = after
        .iter()
        .position(|call| {
            matches!(
                call,
                RenderCall::PlayAnimation {
                    anim: AnimationId::RUN,
                    ..
                }
            )
        })
        .expect("they run");
    assert!(gone < back && back <= runs, "{gone} {back} {runs}");
    assert_eq!(
        after[gone..back]
            .iter()
            .filter(|call| matches!(call, RenderCall::Despawn(_)))
            .count(),
        n_enemies
    );
}

/// Task 4.3.5: what each golden's visuals did, call by call.
#[derive(Debug, Default)]
struct VisualCount {
    fights: u32,
    flights: u32,
    worn: u32,
    taken_off: u32,
    /// Spell visuals and auras with no visual in content: the stub's school colours.
    schools: u32,
}

// Task 4.3.5's Done, on the stub: its own count of live visuals, which the diagnostics panel shows, is 0
// at the end of every fight of every golden, at 1x and on a skip.
#[test]
fn the_stubs_fx_comes_back_to_nothing_after_every_fight() {
    for golden in GOLDENS {
        for cut in [false, true] {
            let steps = play_on(golden, cut, On::Stub);
            let (mut ends, mut most) = (0, 0);
            let mut was_fighting = false;
            for step in &steps {
                most = most.max(step.fx);
                if was_fighting && !step.fighting {
                    ends += 1;
                    assert_eq!(step.fx, 0, "{golden}, cut {cut}: {step:?}");
                }
                if !step.fighting {
                    assert_eq!(step.fx, 0, "{golden}, cut {cut}");
                }
                was_fighting = step.fighting;
            }
            assert!(
                ends > 0 && most > 0,
                "{golden}, cut {cut}: {ends} ends, {most} at most"
            );
        }
    }
}

/// What a model is showing, from the calls so far.
#[derive(Clone, Copy, Debug, Default)]
struct Shown {
    last: Option<AnimationId>,
    hidden: bool,
}

// [PRES-023] Skip reaches exactly the state the sim already produced: played as a skip plays it, each
// model's pose and visibility matches the sim's `status` at every tick of every fight in every golden.
#[test]
fn every_tick_of_a_skip_matches_the_sims_status() {
    for golden in GOLDENS {
        let mut shown: BTreeMap<ModelHandle, Shown> = BTreeMap::new();
        let mut models: BTreeMap<UnitId, ModelHandle> = BTreeMap::new();
        let mut checked = 0;
        for step in play(golden, true) {
            if let Some(EventKind::CombatStarted { units, .. }) = &step.kind {
                models.clear();
                // Enemies in order of spawning, and the party's by slot.
                let mut spawned = 0;
                let first = step.calls.iter().find_map(|call| match call {
                    RenderCall::SetVisible { model, .. } => Some(model.0),
                    _ => None,
                });
                for unit in units {
                    let model = match unit.team {
                        Team::Party => ModelHandle(u32::from(unit.index) + 1),
                        Team::Enemy => {
                            let base = first.expect("an enemy stands");
                            spawned += 1;
                            ModelHandle(base + spawned - 1)
                        }
                    };
                    models.insert(unit.unit, model);
                }
            }
            for call in &step.calls {
                match call {
                    RenderCall::PlayAnimation { model, anim, .. } => {
                        shown.entry(*model).or_default().last = Some(*anim);
                    }
                    RenderCall::SetVisible { model, visible } => {
                        shown.entry(*model).or_default().hidden = !visible;
                    }
                    _ => {}
                }
            }
            for (unit, status) in &step.status {
                let Some(model) = models.get(unit) else {
                    continue;
                };
                let body = shown.get(model).copied().unwrap_or_default();
                checked += 1;
                match status {
                    UnitStatus::Dead => {
                        assert_eq!(body.last, Some(AnimationId::DEATH), "{golden} {unit:?}");
                    }
                    UnitStatus::Fled | UnitStatus::Inactive => {
                        assert!(body.hidden, "{golden} {unit:?} is {status:?}: {body:?}");
                    }
                    UnitStatus::Active => {
                        assert!(!body.hidden, "{golden} {unit:?}: {body:?}");
                        assert_ne!(body.last, Some(AnimationId::DEATH), "{golden} {unit:?}");
                    }
                }
            }
        }
        assert!(checked > 100, "{golden}: {checked}");
    }
}

const LIMIT: u32 = 60_000;

fn app() -> (App, RenderLog) {
    let renderer = RecordingRenderer::new();
    let log = renderer.log();
    let mut app = idle_app::build(AppConfig {
        headless: true,
        content: Some(root().join("../../content/base")),
        seed: Some(1),
        ..AppConfig::default()
    });
    app.insert_resource(ActiveRenderer(Box::new(renderer)));
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        50,
    )));
    app.finish();
    app.cleanup();
    (app, log)
}

fn intent(app: &mut App, intent: Intent) {
    app.world_mut().write_message(intent);
    app.update();
    app.update();
}

fn app_state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn run_state(app: &App) -> Option<RunState> {
    app.world()
        .get_resource::<State<RunState>>()
        .map(|state| *state.get())
}

fn until(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..LIMIT {
        if done(app) {
            return;
        }
        app.update();
    }
    panic!("never: {what}");
}

fn session(app: &App) -> &Session {
    app.world().resource::<Session>()
}

fn answer_first(app: &mut App) {
    let Some(choice) = session(app).pending_choice() else {
        return;
    };
    let at = choice
        .options
        .iter()
        .position(|option| option.enabled)
        .expect("an option");
    let id = choice.id;
    intent(
        app,
        Intent::Issue(Command::ResolveChoice {
            choice: id,
            option: u8::try_from(at).expect("few options"),
            payload: None,
        }),
    );
}

fn command(text: &str) -> Command {
    serde_json::from_str(text).expect("the command parses")
}

fn start_a_run(app: &mut App) {
    until(app, "the main menu", |app| {
        app_state(app) == AppState::MainMenu
    });
    intent(app, Intent::NewGame);
    until(app, "hero creation", |app| {
        app_state(app) == AppState::HeroCreation
    });
    intent(
        app,
        Intent::Issue(command(
            r#"{ "CreateHero": {
                "name": "Fighter", "race": "race:orc", "class": "class:warrior",
                "spec": "spec:warrior.protection",
                "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
            } }"#,
        )),
    );
    app.update();
    answer_first(app);
    until(app, "the hub", |app| app_state(app) == AppState::Hub);
    intent(
        app,
        Intent::Issue(command(
            r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
        )),
    );
}

fn swirl_alpha(app: &mut App) -> f32 {
    let world = app.world_mut();
    let mut swirls = world.query_filtered::<&BackgroundColor, With<Swirl>>();
    swirls.single(world).expect("the swirl").0.alpha()
}

fn fighting(app: &App) -> bool {
    app.world().resource::<CurrentFight>().0.fighting()
}

// §3.5, §3.6 in the real app: a fight comes in under the swirl, drawn on the screen, and goes back to the
// walk where it stopped, with the enemy gone and the swirl clear.
#[test]
fn the_app_swirls_into_a_fight_and_back_to_the_walk() {
    let (mut app, log) = app();
    start_a_run(&mut app);
    until(&mut app, "a fight", fighting);
    // The frame the fight starts on draws the swirl's first step, so it fades in from clear.
    let first = swirl_alpha(&mut app);
    assert!(first < 0.5, "it starts from clear, not covered: {first}");
    let stopped = app
        .world()
        .resource::<CurrentWalk>()
        .0
        .as_ref()
        .expect("the walk")
        .shown();

    let mut peak = 0.0_f32;
    for _ in 0..20 {
        app.update();
        peak = peak.max(swirl_alpha(&mut app));
    }
    assert!(peak > 0.5, "it covered the screen: {peak}");
    assert!(swirl_alpha(&mut app) < f32::EPSILON, "and cleared");
    let spawned = |log: &RenderLog| {
        log.calls()
            .iter()
            .filter(|call| matches!(call, RenderCall::Spawn { .. }))
            .count()
    };
    assert!(spawned(&log) > 5, "and there is an enemy to fight");

    for _ in 0..LIMIT {
        if !fighting(&app) {
            break;
        }
        if run_state(&app) == Some(RunState::Choice) {
            answer_first(&mut app);
        }
        app.update();
    }
    assert!(!fighting(&app), "the fight went");
    let walk = app
        .world()
        .resource::<CurrentWalk>()
        .0
        .as_ref()
        .expect("the walk");
    assert!(walk.shown() >= stopped, "{} {stopped}", walk.shown());
    let despawned = log
        .calls()
        .iter()
        .filter(|call| matches!(call, RenderCall::Despawn(_)))
        .count();
    assert_eq!(
        despawned,
        spawned(&log) - 5,
        "the enemy is gone, the party is not"
    );
    // Task 4.3.5: the fight's spell and aura visuals came and went with it, as diagnostics counts them.
    let visuals = log
        .calls()
        .iter()
        .filter(|call| {
            matches!(
                call,
                RenderCall::SpawnSpellVisual { .. } | RenderCall::AttachAuraVisual { .. }
            )
        })
        .count();
    assert!(visuals > 0, "the fight had visuals");
    let live = app.world().resource::<ActiveRenderer>().0.diagnostics().fx;
    assert_eq!(live, 0, "none outlast it");
    for _ in 0..40 {
        app.update();
    }
    assert!(swirl_alpha(&mut app) < f32::EPSILON, "and it clears again");
}

// Spec 10 §3.4: a skip spends no time on the fight: no swirl, and the one-shots stay out of the log.
#[test]
fn a_skip_goes_straight_to_the_fights_end() {
    let (mut app, log) = app();
    start_a_run(&mut app);
    until(&mut app, "the walk", |app| {
        run_state(app) == Some(RunState::Walk)
    });
    let mark = log.calls().len();
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Digit4,
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
    let skipping = |app: &App| app.world().resource::<Control>().skip() != Skip::Off;
    assert!(skipping(&app), "the key was heard");
    let mut peak = 0.0_f32;
    let mut frames_in_fight = 0;
    for _ in 0..LIMIT {
        if !skipping(&app) {
            break;
        }
        frames_in_fight += u32::from(fighting(&app));
        peak = peak.max(swirl_alpha(&mut app));
        app.update();
    }
    assert!(!skipping(&app), "the skip landed");
    assert!(fighting(&app), "on the fight it skipped");
    assert!(frames_in_fight > 0);
    assert!(peak < f32::EPSILON, "no swirl: {peak}");
    let calls = log.calls().split_off(mark);
    assert!(
        calls
            .iter()
            .any(|call| matches!(call, RenderCall::SetCamera { .. })),
        "and it was staged"
    );
    let one_shots = [
        AnimationId::ATTACK_1H,
        AnimationId::ATTACK_2H,
        AnimationId::ATTACK_UNARMED,
        AnimationId::COMBAT_WOUND,
        AnimationId::BATTLE_ROAR,
    ];
    assert!(
        !clips(&calls).iter().any(|clip| one_shots.contains(&clip.1)),
        "{:?}",
        clips(&calls)
    );

    // That was one fight: the next swirls again.
    until_answering(&mut app, "the walk again", |app| !fighting(app));
    until_answering(&mut app, "the next fight", fighting);
    let mut peak = 0.0_f32;
    for _ in 0..20 {
        app.update();
        peak = peak.max(swirl_alpha(&mut app));
    }
    assert!(peak > 0.5, "{peak}");
}

fn until_answering(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..LIMIT {
        if done(app) {
            return;
        }
        if run_state(app) == Some(RunState::Choice) {
            answer_first(app);
        }
        app.update();
    }
    panic!("never: {what}");
}
