//! The fight (spec 10 §3.6, `[PRES-023]`, `[PRES-043]`), with no Bevy, as [`super::walk`] is: events go in
//! and port calls come out. It borrows the party's bodies from the walk, spawns the enemy's and despawns them.
//!
//! The swirl hides the move both ways. Staging and the way back happen under its cover, half way through,
//! and an event that comes out before then plays on models nobody can see yet. Time here is game time.

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::{PI, TAU};

use idle_content::ContentDb;
use idle_content::id::{AbilityId, PackId};
use idle_content::run::Row;
use idle_render::arena::{
    ROW_OFFSET, WIDE_FOV_DEG, across, offset, on_floor, party_places, party_pose, wide_shot,
};
use idle_render::{
    AnimationId, ArenaOverride, CameraPose, CastPart, FxHandle, ModelHandle, Pose, Renderer, Socket,
};
use idle_sim::EventKind;
use idle_sim::events::UnitSpawn;
use idle_sim::snapshot::{CombatView, UnitStatus};
use idle_sim::state::{Team, UnitId};

use super::unit_visual;
use super::walk::WalkScene;
use crate::tables::anim::{self, Hands, Station, Weapons};
use crate::tables::fx::Visuals;

/// §3.5's swirl, there and back.
pub const SWIRL_SECS: f32 = 0.4;
/// How long a unit runs before it is taken from view, and how far it would get: about the party's speed.
const FLEE_SECS: f32 = 1.6;
const FLEE_YARDS: f32 = 13.0;
/// §3.6's "or fade", on a wipe: how long it takes, and how far it goes, as the summary comes up over it.
const DEFEAT_FADE_SECS: f32 = 1.5;
const DEFEAT_ALPHA: f32 = 0.7;
/// §3.6's cut-ins, in game time, as the rest of the scene. A cast's is over the caster's shoulder for 0.6 s;
/// a big crit's is a brief push in on its target. The blends are the renderer's, in its own seconds.
pub const CUTIN_TAG: &str = "cutin";
/// The tag every class's basic attack carries: the client's white melee swing in combat text
/// (`[PRES-041]`, issue #35).
pub const BASIC_ATTACK_TAG: &str = "basic_attack";
pub const CUTIN_CAST_SECS: f32 = 0.6;
pub const CUTIN_CRIT_SECS: f32 = 0.4;
const CUTIN_BLEND_IN: f32 = 0.15;
const CUTIN_BLEND_OUT: f32 = 0.3;
/// A crit this share of its target's most HP, or more, earns a push in.
const CUTIN_CRIT_SHARE_BP: u64 = 2_500;
/// Over the shoulder: behind the caster, a little to its right, looking past it at the other side.
const SHOULDER_BACK: f32 = 3.0;
const SHOULDER_RIGHT: f32 = 0.9;
const SHOULDER_UP: f32 = 2.3;
const SHOULDER_LOOK_AHEAD: f32 = 8.0;
const SHOULDER_LOOK_UP: f32 = 1.0;
/// How far from the wide shot towards the target a push in goes, and where it looks.
const PUSH_SHARE: f32 = 0.35;
const PUSH_LOOK_UP: f32 = 1.2;
/// §3.6's spell visuals, in game time: how fast one flies from the caster's hand to its target's chest,
/// about a bolt's speed in the client, and how long after it lands the scene ends it itself, which is
/// about an impact's length on the engine. A renderer ends one sooner when it is done.
const MISSILE_YARDS_PER_SEC: f32 = 24.0;
const IMPACT_SECS: f32 = 1.5;

/// A unit the scenes show now, for its floating name (`[PRES-127]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShownUnit<'a> {
    pub model: ModelHandle,
    pub name: &'a str,
    pub team: Team,
    /// A guild hero; a random and an enemy are not.
    pub guild: bool,
}

/// What the next cover does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cover {
    Stage,
    Return,
}

#[derive(Debug)]
struct Body {
    model: ModelHandle,
    team: Team,
    /// The unit's name, as its spawn has it, for its floating name (`[PRES-127]`).
    name: String,
    /// A guild hero, whose name has the guild's under it.
    guild: bool,
    hands: Hands,
    pose: Pose,
    /// As the spawn or the view had it, for a crit's share.
    hp_max: u32,
    /// The ability a cast is holding for.
    casting: Option<String>,
    /// The cast's visual on the caster while it holds (task 4.8.2).
    hold: Option<FxHandle>,
    down: bool,
    fled: bool,
    /// A reinforcement not yet in the fight.
    inactive: bool,
    /// Left to run before it is taken from view.
    fleeing: Option<f32>,
}

impl Body {
    const fn visible(&self) -> bool {
        !self.fled && !self.inactive
    }

    /// Lets go of a cast however it ends: its ability and its visual. Whether one was held.
    fn end_cast(&mut self, renderer: &mut dyn Renderer) -> bool {
        if let Some(fx) = self.hold.take() {
            renderer.stop_fx(fx);
        }
        self.casting.take().is_some()
    }
}

#[derive(Debug)]
struct Fight {
    bodies: BTreeMap<u32, Body>,
    wide: CameraPose,
    /// `CombatEnded` has gone out, and what comes next takes the party back to the walk.
    ended: bool,
    /// Each aura's visual by its holder and its id, from `AuraApplied` to its end.
    auras: BTreeMap<(u32, String), FxHandle>,
    /// Spell visuals in flight or landing, and the game time each has left before the scene ends it.
    flights: Vec<(FxHandle, f32)>,
    /// `--extra-models`' stand-ins (task 4.4.3): no unit's, so nothing but the renderer sees them.
    extras: Vec<ModelHandle>,
    /// A run's preparation fight (`[PRES-118]`): the party alone, and no roar at its end.
    prepare: bool,
}

/// The fight on screen, if any, and the swirl around it.
#[derive(Debug, Default)]
pub struct FightScene {
    weapons: Weapons,
    visuals: Visuals,
    /// Game seconds to the renderer's one, which runs on its own clock: the speed (§3.4).
    pace: f32,
    arenas: Vec<ArenaOverride>,
    fight: Option<Fight>,
    cover: Option<Cover>,
    swirl_clock: Option<f32>,
    defeat_clock: Option<f32>,
    /// Slots of party members left dead for the walk (`no_resurrect`): out of view, as a body does not run.
    laid_out: BTreeSet<u32>,
    /// Whether a cut-in may start: not above 2×, nor while catch-up is on (§3.6). The app says each frame.
    cutins_allowed: bool,
    /// The cut-in on screen, and how long it has left.
    cutin_left: Option<f32>,
    /// Stand-ins each fight adds behind the enemy line, for measuring (`--extra-models`, task 4.4.3).
    extra_models: u8,
}

impl FightScene {
    pub fn new(weapons: Weapons, visuals: Visuals, arenas: Vec<ArenaOverride>) -> Self {
        Self {
            weapons,
            visuals,
            pace: 1.0,
            arenas,
            cutins_allowed: true,
            ..Self::default()
        }
    }

    /// `--extra-models`: from the next fight staged, this many stand-ins behind the enemy line. They
    /// copy the first enemy's look, only stand, and leave with the fight; no event reaches them.
    pub const fn set_extra_models(&mut self, count: u8) {
        self.extra_models = count;
    }

    pub const fn fighting(&self) -> bool {
        self.fight.is_some()
    }

    /// Whether the next cut-in may start (§3.6: off above 2× and when lagging). A cut-in already on screen
    /// plays out.
    pub const fn allow_cutins(&mut self, allowed: bool) {
        self.cutins_allowed = allowed;
    }

    /// How many game seconds pass in one of the renderer's, which the app says each frame, so that a
    /// visual's flight keeps to the game's clock.
    pub fn set_pace(&mut self, game_per_real: f32) {
        if game_per_real.is_finite() && game_per_real > 0.0 {
            self.pace = game_per_real;
        }
    }

    /// The spell and aura visuals the scene holds, which `fx` in diagnostics also counts while they last.
    pub fn visuals_held(&self) -> usize {
        self.fight
            .as_ref()
            .map_or(0, |fight| fight.auras.len() + fight.flights.len())
    }

    /// Whether a cut-in has the camera.
    pub const fn in_cutin(&self) -> bool {
        self.cutin_left.is_some()
    }

    /// The swirl is still on its way in, so nobody stands where the fight will show them.
    pub const fn staging(&self) -> bool {
        matches!(self.cover, Some(Cover::Stage))
    }

    /// The model a unit of the fight on screen has, if it is in view: not fled, not held back.
    pub fn model_of(&self, unit: u32) -> Option<ModelHandle> {
        let body = self.fight.as_ref()?.bodies.get(&unit)?;
        body.visible().then_some(body.model)
    }

    /// `[PRES-127]` Every unit model the scenes show now and that is not down, from the same state that
    /// decides their `set_visible` calls, never the renderer's: with a fight, its bodies in view (not fled,
    /// not held back, not down); with none, the walk's party, but for a hero left dead for the walk. Nothing
    /// while the swirl stages a fight. `--extra-models`' stand-ins are no unit, so are never here. A party
    /// model is listed once, as the fight's when there is one.
    pub fn shown_units<'a>(&'a self, walk: &'a WalkScene) -> Vec<ShownUnit<'a>> {
        if self.staging() {
            return Vec::new();
        }
        if let Some(fight) = &self.fight {
            return fight
                .bodies
                .values()
                .filter(|body| body.visible() && !body.down)
                .map(|body| ShownUnit {
                    model: body.model,
                    name: &body.name,
                    team: body.team,
                    guild: body.guild,
                })
                .collect();
        }
        walk.models()
            .iter()
            .enumerate()
            .filter(|(slot, _)| {
                u32::try_from(*slot).map_or(true, |slot| !self.laid_out.contains(&slot))
            })
            .filter_map(|(slot, model)| {
                let (name, guild) = walk.member(slot)?;
                Some(ShownUnit {
                    model: *model,
                    name,
                    team: Team::Party,
                    guild,
                })
            })
            .collect()
    }

    /// How much of the screen the swirl or the wipe's fade covers, from 0 to 1.
    pub fn cover_alpha(&self) -> f32 {
        let swirl = self.swirl_clock.map_or(0.0, |clock| {
            let half = SWIRL_SECS / 2.0;
            (1.0 - (clock - half).abs() / half).clamp(0.0, 1.0)
        });
        let defeat = self.defeat_clock.map_or(0.0, |clock| {
            (clock / DEFEAT_FADE_SECS).min(1.0) * DEFEAT_ALPHA
        });
        swirl.max(defeat)
    }

    /// What this scene does with an event dispatch let out, after the walk has seen it. `cut` is catch-up's
    /// last stage or a skip: no one-shots, and no time spent on what nobody will see (spec 10 §3.4).
    pub fn on_event(
        &mut self,
        kind: &EventKind,
        cut: bool,
        walk: &mut WalkScene,
        content: &ContentDb,
        renderer: &mut dyn Renderer,
    ) {
        match kind {
            EventKind::CombatStarted {
                pack,
                units,
                prepare,
            } => {
                let inactive = inactive_of(content, pack);
                let cast: Vec<_> = units
                    .iter()
                    .map(|unit| (unit, status_at_start(unit, &inactive)))
                    .collect();
                self.stage(&cast, *prepare, cut, walk, content, renderer);
            }
            EventKind::SegmentEntered { .. }
            | EventKind::WalkProgress { .. }
            | EventKind::NodeReached { .. } => {
                if self.fight.as_ref().is_some_and(|fight| fight.ended)
                    && self.cover != Some(Cover::Return)
                {
                    self.take_cover(walk, renderer);
                    self.begin_cover(Cover::Return, cut, walk, renderer);
                }
            }
            EventKind::CastStarted {
                unit,
                ability,
                targets,
                ..
            } => {
                self.on_cast(unit.0, ability, targets, cut, content, renderer);
                if !cut && has_cutin(content, ability) {
                    self.over_the_shoulder(unit.0, renderer);
                }
            }
            EventKind::CastInterrupted { unit } => {
                if let Some(body) = self.body(unit.0)
                    && body.end_cast(renderer)
                {
                    let model = body.model;
                    renderer.play_animation(model, AnimationId::STAND, true);
                }
            }
            EventKind::AbilityUsed {
                unit,
                ability,
                targets,
            } => {
                self.on_ability(unit.0, ability, cut, content, renderer);
                if !cut {
                    self.fly(unit.0, ability, targets, renderer);
                }
            }
            EventKind::AuraApplied { target, aura, .. }
            | EventKind::AuraRefreshed { target, aura, .. } => {
                self.wear(target.0, aura, renderer);
            }
            EventKind::AuraRemoved { target, aura } | EventKind::AuraExpired { target, aura } => {
                self.take_off(target.0, aura, renderer);
            }
            EventKind::Damage {
                target,
                amount,
                hp,
                crit,
                ..
            } if !cut => {
                if *crit {
                    self.push_in(target.0, *amount, renderer);
                }
                // A cast holds through it, as the port would drop the loop for a flinch.
                if *amount > 0
                    && *hp > 0
                    && let Some(body) = self.body(target.0)
                    && !body.down
                    && !body.fled
                    && body.casting.is_none()
                {
                    let model = body.model;
                    renderer.play_animation(model, AnimationId::COMBAT_WOUND, false);
                }
            }
            EventKind::UnitDied { unit, .. } => {
                if let Some(body) = self.body(unit.0) {
                    body.down = true;
                    body.end_cast(renderer);
                    let model = body.model;
                    renderer.play_animation(model, AnimationId::DEATH, false);
                }
            }
            EventKind::UnitFled { unit } => self.on_fled(unit.0, cut, renderer),
            EventKind::UnitResurrected { unit, .. } => {
                self.on_raised(unit.0, cut, walk, renderer);
            }
            EventKind::UnitActivated { unit } => {
                let covered = self.cover == Some(Cover::Stage);
                if let Some(body) = self.body(unit.0) {
                    body.inactive = false;
                    if !covered {
                        let model = body.model;
                        renderer.set_visible(model, true);
                    }
                }
            }
            EventKind::CombatEnded { victory, .. } => self.on_ended(*victory, cut, renderer),
            EventKind::PartyHpChanged { slot, hp, .. } if *hp > 0 => {
                self.stands_again(u32::from(*slot), walk, renderer);
            }
            _ => {}
        }
    }

    /// A save loaded mid-fight, which gets no `CombatStarted`: the same rows, each unit as its view says,
    /// with no swirl as the loader was the cover.
    pub fn load(
        &mut self,
        view: &CombatView,
        walk: &mut WalkScene,
        content: &ContentDb,
        renderer: &mut dyn Renderer,
    ) {
        let cast: Vec<_> = view
            .units
            .iter()
            .map(|unit| (&unit.spawn, unit.status))
            .collect();
        // Only a preparation fight has no enemy (spec 06 §3.11); the view does not say otherwise.
        let prepare = view.units.iter().all(|unit| unit.spawn.team == Team::Party);
        self.stage(&cast, prepare, true, walk, content, renderer);
        for unit in &view.units {
            if let Some(cast) = &unit.cast {
                self.on_cast(
                    unit.spawn.unit.0,
                    &cast.ability,
                    &cast.targets,
                    false,
                    content,
                    renderer,
                );
            }
            for aura in &unit.auras {
                self.wear(unit.spawn.unit.0, &aura.aura, renderer);
            }
        }
    }

    /// A frame's worth of game time, after the frame's events and the walk's own.
    pub fn advance(&mut self, dt_secs: f32, walk: &mut WalkScene, renderer: &mut dyn Renderer) {
        let dt = if dt_secs.is_finite() {
            dt_secs.max(0.0)
        } else {
            0.0
        };
        if let Some(fight) = &mut self.fight {
            fight.flights.retain_mut(|(fx, left)| {
                *left -= dt;
                let landed = *left <= 0.0;
                if landed {
                    renderer.stop_fx(*fx);
                }
                !landed
            });
            for body in fight.bodies.values_mut() {
                if let Some(left) = &mut body.fleeing {
                    *left -= dt;
                    if *left <= 0.0 {
                        body.fleeing = None;
                        renderer.set_visible(body.model, false);
                    }
                }
            }
        }
        if let Some(clock) = &mut self.defeat_clock {
            *clock += dt;
        }
        if let Some(left) = &mut self.cutin_left {
            *left -= dt;
            if *left <= 0.0 {
                self.end_cutin(renderer);
            }
        }
        if let Some(clock) = &mut self.swirl_clock {
            *clock += dt;
            let now = *clock;
            if now >= SWIRL_SECS / 2.0 {
                self.take_cover(walk, renderer);
            }
            if now >= SWIRL_SECS {
                self.swirl_clock = None;
            }
        }
    }

    /// Lets go of the enemy's models. The party's are the walk's to let go of.
    pub fn end(&mut self, renderer: &mut dyn Renderer) {
        self.cover = None;
        self.swirl_clock = None;
        self.defeat_clock = None;
        self.laid_out.clear();
        self.drop_fight(renderer);
    }

    /// The models a spell from `caster` reaches, in the sim's order, for a beam (task 5.4.4): those
    /// on screen, less the caster itself.
    fn target_models(&self, caster: u32, targets: &[UnitId]) -> Vec<ModelHandle> {
        let Some(fight) = &self.fight else {
            return Vec::new();
        };
        targets
            .iter()
            .filter(|target| target.0 != caster)
            .filter_map(|target| fight.bodies.get(&target.0))
            .filter(|body| body.visible())
            .map(|body| body.model)
            .collect()
    }

    fn body(&mut self, unit: u32) -> Option<&mut Body> {
        self.fight.as_mut()?.bodies.get_mut(&unit)
    }

    /// Where a cut-in may start: a fight on screen and still going, with nothing covering it or cutting to
    /// it already.
    fn may_cut_in(&self) -> bool {
        self.cutins_allowed
            && self.cutin_left.is_none()
            && self.cover.is_none()
            && self.swirl_clock.is_none()
            && self.fight.as_ref().is_some_and(|fight| !fight.ended)
    }

    /// §3.6: a `cutin` cast, over the caster's shoulder, looking at the other side.
    fn over_the_shoulder(&mut self, unit: u32, renderer: &mut dyn Renderer) {
        if !self.may_cut_in() {
            return;
        }
        let Some(body) = self.body(unit).filter(|body| !body.down && body.visible()) else {
            return;
        };
        let Pose { pos, yaw } = body.pose;
        let [x, y, z] = offset(pos, yaw, -SHOULDER_BACK, -SHOULDER_RIGHT);
        let [lx, ly, lz] = offset(pos, yaw, SHOULDER_LOOK_AHEAD, 0.0);
        let pose = CameraPose {
            pos: [x, y, z + SHOULDER_UP],
            look_at: [lx, ly, lz + SHOULDER_LOOK_UP],
            fov_deg: WIDE_FOV_DEG,
            pull_in: true,
        };
        renderer.set_camera(pose, CUTIN_BLEND_IN);
        self.cutin_left = Some(CUTIN_CAST_SECS);
    }

    /// §3.6: a crit of a quarter of its target's most HP or more, a brief push in on the target.
    fn push_in(&mut self, unit: u32, amount: u32, renderer: &mut dyn Renderer) {
        if !self.may_cut_in() {
            return;
        }
        let Some(fight) = &self.fight else {
            return;
        };
        let Some(body) = fight.bodies.get(&unit).filter(|body| body.visible()) else {
            return;
        };
        if u64::from(amount) * 10_000 < u64::from(body.hp_max) * CUTIN_CRIT_SHARE_BP
            || body.hp_max == 0
        {
            return;
        }
        let target = body.pose.pos;
        let wide = fight.wide.pos;
        let lerp = |i: usize| wide[i] + (target[i] - wide[i]) * PUSH_SHARE;
        let pose = CameraPose {
            pos: [lerp(0), lerp(1), lerp(2)],
            look_at: [target[0], target[1], target[2] + PUSH_LOOK_UP],
            fov_deg: WIDE_FOV_DEG,
            pull_in: true,
        };
        renderer.set_camera(pose, CUTIN_BLEND_IN);
        self.cutin_left = Some(CUTIN_CRIT_SECS);
    }

    /// The cut-in is over: back to the wide shot, if the fight is still on screen to show.
    fn end_cutin(&mut self, renderer: &mut dyn Renderer) {
        if self.cutin_left.take().is_some()
            && let Some(fight) = &self.fight
        {
            renderer.set_camera(fight.wide, CUTIN_BLEND_OUT);
        }
    }

    /// Whatever the last swirl still has to do, done now.
    fn take_cover(&mut self, walk: &mut WalkScene, renderer: &mut dyn Renderer) {
        match self.cover.take() {
            Some(Cover::Stage) => self.place_all(renderer),
            Some(Cover::Return) => self.back_to_the_walk(walk, renderer),
            None => {}
        }
    }

    fn begin_cover(
        &mut self,
        cover: Cover,
        at_once: bool,
        walk: &mut WalkScene,
        renderer: &mut dyn Renderer,
    ) {
        self.cover = Some(cover);
        if at_once {
            self.swirl_clock = None;
            self.take_cover(walk, renderer);
        } else {
            self.swirl_clock = Some(0.0);
        }
    }

    fn stage(
        &mut self,
        cast: &[(&UnitSpawn, UnitStatus)],
        prepare: bool,
        at_once: bool,
        walk: &mut WalkScene,
        content: &ContentDb,
        renderer: &mut dyn Renderer,
    ) {
        self.take_cover(walk, renderer);
        self.drop_fight(renderer);
        walk.suspend();

        let (origin, yaw, arena) = self.arena_for(walk);
        let clear = arena.and_then(|a| a.clear_left);
        let mut poses = staging(origin, yaw, clear, cast, content);
        if let Some(arena) = arena {
            on_floor(&mut poses, arena);
        }
        let mut bodies = BTreeMap::new();
        for ((unit, status), pose) in cast.iter().zip(poses) {
            let model = match unit.team {
                Team::Party => walk.models().get(usize::from(unit.index)).copied(),
                Team::Enemy => {
                    let visual = unit_visual(&unit.visual);
                    let model = renderer.spawn(&visual, &unit.name, pose);
                    renderer.set_visible(model, false);
                    Some(model)
                }
            };
            let Some(model) = model else {
                continue;
            };
            let guild = unit.team == Team::Party
                && walk
                    .member(usize::from(unit.index))
                    .is_some_and(|(_, guild)| guild);
            let down = *status == UnitStatus::Dead;
            if down {
                renderer.play_animation(model, AnimationId::DEATH, false);
            } else if unit.team == Team::Enemy {
                renderer.play_animation(model, AnimationId::STAND, true);
            }
            bodies.insert(
                unit.unit.0,
                Body {
                    model,
                    team: unit.team,
                    name: unit.name.clone(),
                    guild,
                    hands: self.weapons.hands(&unit.visual),
                    pose,
                    hp_max: unit.hp_max,
                    casting: None,
                    hold: None,
                    down,
                    fled: *status == UnitStatus::Fled,
                    inactive: *status == UnitStatus::Inactive,
                    fleeing: None,
                },
            );
        }
        let extras = self.stand_ins(cast, origin, yaw, renderer);
        self.defeat_clock = None;
        self.fight = Some(Fight {
            bodies,
            wide: wide_shot(origin, yaw),
            ended: false,
            auras: BTreeMap::new(),
            flights: Vec::new(),
            extras,
            prepare,
        });
        self.begin_cover(Cover::Stage, at_once, walk, renderer);
    }

    /// `--extra-models`' row, a rank behind the enemy's back row, hidden until the swirl's middle as the
    /// enemies are. None when the fight has no enemy to copy.
    fn stand_ins(
        &self,
        cast: &[(&UnitSpawn, UnitStatus)],
        origin: [f32; 3],
        yaw: f32,
        renderer: &mut dyn Renderer,
    ) -> Vec<ModelHandle> {
        let Some((first, _)) = cast.iter().find(|(unit, _)| unit.team == Team::Enemy) else {
            return Vec::new();
        };
        let visual = unit_visual(&first.visual);
        let count = usize::from(self.extra_models);
        (0..count)
            .map(|i| {
                let pose = Pose {
                    pos: offset(origin, yaw, 3.0 * ROW_OFFSET, across(i, count)),
                    yaw: (yaw + PI).rem_euclid(TAU),
                };
                let model = renderer.spawn(&visual, &first.name, pose);
                renderer.set_visible(model, false);
                renderer.play_animation(model, AnimationId::STAND, true);
                model
            })
            .collect()
    }

    /// `[PRES-043]`: the arena of this segment nearest the party (a boss segment has one, at its node),
    /// or with none, as on a stand-in path, where the party is, facing the way it was going.
    fn arena_for(&self, walk: &WalkScene) -> ([f32; 3], f32, Option<&ArenaOverride>) {
        let segment = walk.segment_shown();
        let (here, yaw) = walk.place_shown();
        let flat = |p: [f32; 3]| (p[0] - here[0]).powi(2) + (p[1] - here[1]).powi(2);
        self.arenas
            .iter()
            .filter(|arena| Some(arena.segment) == segment)
            .min_by(|a, b| flat(a.origin).total_cmp(&flat(b.origin)))
            .map_or((here, yaw, None), |arena| {
                (arena.origin, arena.facing, Some(arena))
            })
    }

    /// Under the swirl: everyone to their marks, and the wide shot.
    fn place_all(&mut self, renderer: &mut dyn Renderer) {
        let Some(fight) = &self.fight else {
            return;
        };
        for (unit, body) in &fight.bodies {
            renderer.set_pose(body.model, body.pose, 0.0);
            match body.team {
                Team::Enemy => renderer.set_visible(body.model, body.visible()),
                Team::Party => {
                    if !body.visible() {
                        renderer.set_visible(body.model, false);
                    } else if self.laid_out.contains(unit) {
                        renderer.set_visible(body.model, true);
                    }
                }
            }
        }
        for model in &fight.extras {
            renderer.set_visible(*model, true);
        }
        self.laid_out.clear();
        renderer.set_camera(fight.wide, 0.0);
    }

    /// A cast's loop, and its visual on the caster while it holds: only on a fight in view and going
    /// on, as for [`Self::fly`].
    fn on_cast(
        &mut self,
        unit: u32,
        ability: &str,
        targets: &[UnitId],
        cut: bool,
        content: &ContentDb,
        renderer: &mut dyn Renderer,
    ) {
        let shown =
            !cut && self.cover.is_none() && self.fight.as_ref().is_some_and(|fight| !fight.ended);
        let visual = self.visuals.ability(ability).filter(|_| shown).cloned();
        let reached = self.target_models(unit, targets);
        let Some(body) = self.body(unit) else {
            return;
        };
        body.end_cast(renderer);
        body.casting = Some(ability.to_owned());
        let model = body.model;
        if let Some(visual) = visual
            && body.visible()
            && !body.down
        {
            body.hold = Some(renderer.cast_visual(model, &visual, CastPart::Hold, &reached));
        }
        let hold = anim::of_ability(content, ability).and_then(|(row, _)| anim::cast_loop(row));
        if let Some(hold) = hold {
            renderer.play_animation(model, hold, true);
        }
    }

    fn on_ability(
        &mut self,
        unit: u32,
        ability: &str,
        cut: bool,
        content: &ContentDb,
        renderer: &mut dyn Renderer,
    ) {
        let Some(body) = self.body(unit) else {
            return;
        };
        if body.down || body.fled {
            return;
        }
        // A proc fired in the middle of somebody's cast does not break it.
        let was_casting = match &body.casting {
            Some(casting) if casting == ability => true,
            Some(_) => return,
            None => false,
        };
        body.end_cast(renderer);
        let (model, hands) = (body.model, body.hands);
        let clip = anim::of_ability(content, ability)
            .and_then(|(row, school)| anim::one_shot(row, hands, school));
        match clip {
            Some(clip) if !cut => renderer.play_animation(model, clip, false),
            _ if was_casting => renderer.play_animation(model, AnimationId::STAND, true),
            _ => {}
        }
    }

    /// §3.6: `AbilityUsed`'s visual from the caster's hand to each target's chest, or its own with none.
    /// Only on a fight in view and going on: under the swirl the models stand where they will not be.
    fn fly(&mut self, unit: u32, ability: &str, targets: &[UnitId], renderer: &mut dyn Renderer) {
        if self.cover.is_some() {
            return;
        }
        let pace = self.pace;
        let reached = self.target_models(unit, targets);
        let Some(visual) = self.visuals.ability(ability) else {
            return;
        };
        let Some(fight) = &mut self.fight else {
            return;
        };
        if fight.ended {
            return;
        }
        let Some(caster) = fight
            .bodies
            .get(&unit)
            .filter(|body| body.visible() && !body.down)
        else {
            return;
        };
        // The cast kit flashes on the caster as the spell goes. It ends itself, but the scene stops it as it
        // does a landed flight, so a renderer that is not drawing still comes back to no visuals.
        let release = renderer.cast_visual(caster.model, visual, CastPart::Release, &reached);
        fight.flights.push((release, IMPACT_SECS));
        let from = renderer.anchor(caster.model, Socket::HandR);
        let lone = [UnitId(unit)];
        let targets = if targets.is_empty() {
            &lone[..]
        } else {
            targets
        };
        for target in targets {
            let Some(body) = fight.bodies.get(&target.0).filter(|body| body.visible()) else {
                continue;
            };
            let to = renderer.anchor(body.model, Socket::Chest);
            let flight = distance(from, to) / MISSILE_YARDS_PER_SEC;
            let fx = renderer.spawn_spell_visual(visual, from, to, flight / pace);
            fight.flights.push((fx, flight + IMPACT_SECS));
        }
    }

    /// An aura's visual on its holder, once however often it is applied again.
    fn wear(&mut self, unit: u32, aura: &str, renderer: &mut dyn Renderer) {
        let Some(visual) = self.visuals.aura(aura) else {
            return;
        };
        let Some(fight) = &mut self.fight else {
            return;
        };
        let Some(body) = fight.bodies.get(&unit) else {
            return;
        };
        let model = body.model;
        fight
            .auras
            .entry((unit, aura.to_owned()))
            .or_insert_with(|| renderer.attach_aura_visual(model, visual));
    }

    fn take_off(&mut self, unit: u32, aura: &str, renderer: &mut dyn Renderer) {
        if let Some(fight) = &mut self.fight
            && let Some(fx) = fight.auras.remove(&(unit, aura.to_owned()))
        {
            renderer.stop_fx(fx);
        }
    }

    fn on_fled(&mut self, unit: u32, cut: bool, renderer: &mut dyn Renderer) {
        let Some(body) = self.body(unit) else {
            return;
        };
        body.fled = true;
        body.end_cast(renderer);
        let model = body.model;
        if cut {
            renderer.set_visible(model, false);
            return;
        }
        body.fleeing = Some(FLEE_SECS);
        // It faces its way into the fight, so away is behind it.
        let yaw = (body.pose.yaw + PI).rem_euclid(TAU);
        let pose = Pose {
            pos: offset(body.pose.pos, yaw, FLEE_YARDS, 0.0),
            yaw,
        };
        renderer.play_animation(model, AnimationId::RUN, true);
        renderer.set_pose(model, pose, FLEE_SECS);
    }

    fn on_raised(&mut self, unit: u32, cut: bool, walk: &WalkScene, renderer: &mut dyn Renderer) {
        let covered = self.cover == Some(Cover::Stage);
        let Some(body) = self.body(unit) else {
            self.stands_again(unit, walk, renderer);
            return;
        };
        let was_gone = body.fled;
        body.down = false;
        body.fled = false;
        body.fleeing = None;
        let (model, pose) = (body.model, body.pose);
        if was_gone && !covered {
            renderer.set_pose(model, pose, 0.0);
            renderer.set_visible(model, true);
        }
        if cut {
            renderer.play_animation(model, AnimationId::STAND, true);
        } else {
            renderer.play_animation(model, AnimationId::RISE, false);
        }
    }

    /// A party member raised on the walk, between fights, comes back into view.
    fn stands_again(&mut self, slot: u32, walk: &WalkScene, renderer: &mut dyn Renderer) {
        if self.fight.is_none()
            && self.laid_out.remove(&slot)
            && let Some(model) = walk.models().get(slot as usize)
        {
            renderer.play_animation(*model, AnimationId::STAND, true);
            renderer.set_visible(*model, true);
        }
    }

    fn on_ended(&mut self, victory: bool, cut: bool, renderer: &mut dyn Renderer) {
        if !victory {
            self.defeat_clock = Some(0.0);
        }
        // The roar or the fade is seen from the wide shot.
        self.end_cutin(renderer);
        let Some(fight) = &mut self.fight else {
            return;
        };
        fight.ended = true;
        // Nobody was beaten in a preparation (`[PRES-118]`).
        let roar = victory && !cut && !fight.prepare;
        for body in fight.bodies.values_mut() {
            if body.fleeing.take().is_some() {
                renderer.set_visible(body.model, false);
            }
            let held = body.end_cast(renderer);
            if body.down || body.fled {
                continue;
            }
            if roar && body.team == Team::Party {
                renderer.play_animation(body.model, AnimationId::BATTLE_ROAR, false);
            } else if held {
                renderer.play_animation(body.model, AnimationId::STAND, true);
            }
        }
    }

    /// Under the swirl again: the enemy goes, and the party stands in its column where it stopped. A hero
    /// still down has no way to walk, so is out of view until something raises them.
    fn back_to_the_walk(&mut self, walk: &mut WalkScene, renderer: &mut dyn Renderer) {
        if let Some(fight) = &self.fight {
            for (unit, body) in &fight.bodies {
                if body.team != Team::Party {
                    continue;
                }
                if body.down {
                    self.laid_out.insert(*unit);
                    renderer.set_visible(body.model, false);
                } else if body.fled {
                    renderer.play_animation(body.model, AnimationId::STAND, true);
                    renderer.set_visible(body.model, true);
                }
            }
        }
        self.drop_fight(renderer);
        walk.resume(renderer);
    }

    fn drop_fight(&mut self, renderer: &mut dyn Renderer) {
        self.cutin_left = None;
        if let Some(fight) = self.fight.take() {
            // `fx` back to 0 at the fight's end (task 4.3.5): an aura the fight did not end, as a run
            // aura's, and a visual still landing.
            for fx in fight.auras.values() {
                renderer.stop_fx(*fx);
            }
            for (fx, _) in &fight.flights {
                renderer.stop_fx(*fx);
            }
            for fx in fight.bodies.values().filter_map(|body| body.hold) {
                renderer.stop_fx(fx);
            }
            for body in fight.bodies.values() {
                if body.team == Team::Enemy {
                    renderer.despawn(body.model);
                }
            }
            for model in fight.extras {
                renderer.despawn(model);
            }
        }
    }
}

/// Whether content tags an ability for §3.6's cast cut-in.
pub fn has_cutin(content: &ContentDb, ability: &str) -> bool {
    AbilityId::new(ability)
        .ok()
        .and_then(|id| content.by_id(&id))
        .is_some_and(|def| def.tags.iter().any(|tag| tag == CUTIN_TAG))
}

/// Whether content tags an ability as a basic attack, which floats in the client's white
/// (`[PRES-041]`).
pub fn is_basic_attack(content: &ContentDb, ability: &str) -> bool {
    AbilityId::new(ability)
        .ok()
        .and_then(|id| content.by_id(&id))
        .is_some_and(|def| def.tags.iter().any(|tag| tag == BASIC_ATTACK_TAG))
}

/// A unit as `CombatStarted` has it: down if it comes with no HP (ADR-0034), and held back if its pack says.
fn status_at_start(unit: &UnitSpawn, inactive: &[bool]) -> UnitStatus {
    let held_back = unit.team == Team::Enemy
        && inactive
            .get(usize::from(unit.index))
            .copied()
            .unwrap_or(false);
    if unit.hp == 0 {
        UnitStatus::Dead
    } else if held_back {
        UnitStatus::Inactive
    } else {
        UnitStatus::Active
    }
}

fn inactive_of(content: &ContentDb, pack: &str) -> Vec<bool> {
    PackId::new(pack)
        .ok()
        .and_then(|id| content.by_id(&id))
        .map_or_else(Vec::new, |pack| {
            pack.units
                .iter()
                .map(|unit| unit.inactive_at_start)
                .collect()
        })
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let [x, y, z] = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    (x * x + y * y + z * z).sqrt()
}

/// §3.6's diagram: each unit's place, in `cast`'s order. The party goes by station ([`party_places`]),
/// squeezed into an arena clear `clear` yards either side; an enemy row is centred and runs from the left.
fn staging(
    origin: [f32; 3],
    yaw: f32,
    clear: Option<f32>,
    cast: &[(&UnitSpawn, UnitStatus)],
    content: &ContentDb,
) -> Vec<Pose> {
    let mut poses = vec![Pose { pos: origin, yaw }; cast.len()];
    let facing_party = (yaw + PI).rem_euclid(TAU);

    let mut party: Vec<(Station, usize)> = Vec::new();
    let (mut enemy_front, mut enemy_back) = (Vec::new(), Vec::new());
    for (at, (unit, _)) in cast.iter().enumerate() {
        match unit.team {
            Team::Party => party.push((anim::station_of(content, &unit.source), at)),
            Team::Enemy if unit.row == Row::Back => enemy_back.push(at),
            Team::Enemy => enemy_front.push(at),
        }
    }
    party.sort_unstable();
    let stations: Vec<Station> = party.iter().map(|(station, _)| *station).collect();
    for ((_, at), place) in party.iter().zip(party_places(&stations, clear)) {
        poses[*at] = party_pose(origin, yaw, place);
    }

    let mut place = |at: usize, forward: f32, left: f32, facing: f32| {
        poses[at] = Pose {
            pos: offset(origin, yaw, forward, left),
            yaw: facing,
        };
    };
    for (i, at) in enemy_front.iter().enumerate() {
        place(*at, ROW_OFFSET, across(i, enemy_front.len()), facing_party);
    }
    for (i, at) in enemy_back.iter().enumerate() {
        let left = across(i, enemy_back.len());
        place(*at, 2.0 * ROW_OFFSET, left, facing_party);
    }
    poses
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, OnceLock};

    use idle_content::common::Rarity;
    use idle_content::run::HeldWeapons;
    use idle_render::arena::{
        ARC_LATERAL, ARC_RADIUS, FIFTH_BACK, HEALER_PLACE, MELEE_PLACES, TANK_PLACE, arena_places,
    };
    use idle_render::{RecordingRenderer, RenderCall, RenderLog, SpellVisualRef, Waypoint};
    use idle_sim::events::{CharacterLook, PartyMemberView, UnitTotals, UnitVisual};
    use idle_sim::snapshot::{CastView, CombatUnitView};
    use idle_sim::state::{Appearance, Tick, UnitId};

    use super::super::walk::{WalkPath, segment_spans};
    use super::*;

    fn db() -> &'static Arc<ContentDb> {
        static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
        DB.get_or_init(|| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
            Arc::new(idle_content::load_dir(path).expect("the base pack"))
        })
    }

    const SPECS: [&str; 5] = [
        "spec:paladin.holy",
        "spec:hunter.marksmanship",
        "spec:warrior.protection",
        "spec:mage.fire",
        "spec:rogue.combat",
    ];

    fn look() -> CharacterLook {
        CharacterLook {
            race_id: 2,
            class: "class:warrior".to_owned(),
            appearance: Appearance {
                gender: 0,
                skin: 0,
                face: 0,
                hair_style: 0,
                hair_color: 0,
                facial_feature: 0,
            },
            gear: BTreeMap::new(),
        }
    }

    fn party() -> Vec<PartyMemberView> {
        (0..5)
            .map(|slot| PartyMemberView {
                slot,
                hero: None,
                name: format!("Member {slot}"),
                race: "race:orc".to_owned(),
                spec: SPECS[usize::from(slot)].to_owned(),
                level: 1,
                rarity: Rarity::Common,
                look: look(),
            })
            .collect()
    }

    fn spawn(id: u32, team: Team, row: Row, index: u8, source: &str) -> UnitSpawn {
        UnitSpawn {
            unit: UnitId(id),
            team,
            row,
            index,
            source: source.to_owned(),
            name: format!("Unit {id}"),
            visual: match team {
                Team::Party => UnitVisual::Character(look()),
                Team::Enemy => UnitVisual::Creature {
                    display_id: 100 + id,
                    held: HeldWeapons::default(),
                },
            },
            level: 1,
            hp: 100,
            hp_max: 100,
            resource: None,
            resource_now: 0,
            resource_max: 0,
            abilities: Vec::new(),
        }
    }

    /// The five above, ids by slot as the sim has them, then `enemies` in rows front, front, back, ...
    fn units(enemies: u32) -> Vec<UnitSpawn> {
        let mut units: Vec<_> = (0..5u8)
            .map(|slot| {
                let source = SPECS[usize::from(slot)];
                spawn(u32::from(slot), Team::Party, Row::Front, slot, source)
            })
            .collect();
        for i in 0..enemies {
            let row = if i < 2 { Row::Front } else { Row::Back };
            let index = u8::try_from(i).expect("few");
            units.push(spawn(5 + i, Team::Enemy, row, index, "creature:x"));
        }
        units
    }

    struct Fixture {
        walk: WalkScene,
        fight: FightScene,
        renderer: Box<dyn Renderer>,
        log: RenderLog,
    }

    fn point(pos: [f32; 3]) -> Waypoint {
        Waypoint {
            pos,
            yaw: 0.0,
            camera: None,
        }
    }

    /// 200 yards north in one segment, the party half way up it.
    fn fixture(arenas: Vec<ArenaOverride>) -> Fixture {
        fixture_at(arenas, (0, 5000))
    }

    /// As [`fixture`], the party at `progress` (segment index, basis points).
    fn fixture_at(arenas: Vec<ArenaOverride>, progress: (u16, u16)) -> Fixture {
        let recording = RecordingRenderer::new();
        let log = recording.log();
        let mut renderer: Box<dyn Renderer> = Box::new(recording);
        let path = WalkPath::new(vec![point([0.0, 0.0, 5.0]), point([200.0, 0.0, 5.0])]);
        let spans = segment_spans(&path, &[], 1);
        let walk = WalkScene::start(path, spans, &party(), progress, renderer.as_mut());
        Fixture {
            walk,
            fight: FightScene::new(Weapons::of(db()), Visuals::of(db()), arenas),
            renderer,
            log,
        }
    }

    impl Fixture {
        fn send(&mut self, kind: &EventKind) {
            self.send_cut(kind, false);
        }

        fn send_cut(&mut self, kind: &EventKind, cut: bool) {
            self.walk.on_event(kind, self.renderer.as_mut());
            self.fight
                .on_event(kind, cut, &mut self.walk, db(), self.renderer.as_mut());
        }

        fn advance(&mut self, secs: f32) {
            self.walk.advance(secs, self.renderer.as_mut());
            self.fight
                .advance(secs, &mut self.walk, self.renderer.as_mut());
        }

        fn start_fight(&mut self, units: Vec<UnitSpawn>) {
            self.send(&started(units));
        }

        /// A fight of `enemies`, staged and past its swirl.
        fn in_fight(&mut self, enemies: u32) {
            self.start_fight(units(enemies));
            self.advance(SWIRL_SECS);
        }

        fn mark(&self) -> usize {
            self.log.len()
        }

        fn since(&self, mark: usize) -> Vec<RenderCall> {
            self.log.calls_since(mark)
        }

        fn model(&self, unit: u32) -> ModelHandle {
            self.fight
                .fight
                .as_ref()
                .expect("a fight")
                .bodies
                .get(&unit)
                .expect("the unit")
                .model
        }

        fn pose(&self, unit: u32) -> Pose {
            let model = self.model(unit);
            self.log
                .calls()
                .into_iter()
                .rev()
                .find_map(|call| match call {
                    RenderCall::SetPose { model: m, pose, .. } if m == model => Some(pose),
                    _ => None,
                })
                .expect("placed")
        }
    }

    fn started(units: Vec<UnitSpawn>) -> EventKind {
        EventKind::CombatStarted {
            pack: "pack:no_such".to_owned(),
            units,
            prepare: false,
        }
    }

    fn ended(victory: bool) -> EventKind {
        EventKind::CombatEnded {
            victory,
            totals: Vec::<UnitTotals>::new(),
        }
    }

    fn walking() -> EventKind {
        EventKind::WalkProgress {
            index: 0,
            progress_bp: 5100,
        }
    }

    fn died(unit: u32) -> EventKind {
        EventKind::UnitDied {
            unit: UnitId(unit),
            killer: None,
        }
    }

    fn used(unit: u32, ability: &str) -> EventKind {
        EventKind::AbilityUsed {
            unit: UnitId(unit),
            ability: ability.to_owned(),
            targets: Vec::new(),
        }
    }

    fn cast(unit: u32, ability: &str) -> EventKind {
        EventKind::CastStarted {
            unit: UnitId(unit),
            ability: ability.to_owned(),
            targets: Vec::new(),
            ends_at: Tick(99),
        }
    }

    fn hit(target: u32) -> EventKind {
        EventKind::Damage {
            source: UnitId(5),
            target: UnitId(target),
            amount: 10,
            school: idle_content::common::School::Physical,
            crit: false,
            absorbed: 0,
            overkill: 0,
            hp: 50,
        }
    }

    fn anims(calls: &[RenderCall]) -> Vec<(ModelHandle, AnimationId, bool)> {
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

    fn near(actual: [f32; 3], wanted: [f32; 3]) {
        let off: f32 = actual
            .iter()
            .zip(wanted)
            .map(|(a, b)| (a - b) * (a - b))
            .sum();
        assert!(off < 1e-4, "{actual:?} is not {wanted:?}");
    }

    // [PRES-044] [PRES-043] Spec 10 §3.6's diagram (issue #2) on a party walking north at y = 0, so left
    // is +y: the tank on the centre line, the melee beside the enemy front row, the healer behind the
    // tank on the arc's middle and the ranged on its sides, the enemy's rows ahead, each side facing the other. The party's order in the
    // view is not its order on the floor.
    #[test]
    fn units_stand_in_the_specs_rows() {
        let mut f = fixture(Vec::new());
        f.in_fight(4);
        let z = 5.0;
        let arc = |left: f32| 100.0 - (49.0 - left * left).sqrt();
        near(f.pose(2).pos, [98.0, 0.0, z]); // the tank, alone in front
        near(f.pose(4).pos, [101.5, -3.75, z]); // the rogue, beside the enemy front row
        near(f.pose(0).pos, [93.0, 0.0, z]); // the healer, behind the tank
        near(f.pose(1).pos, [arc(3.0), 3.0, z]); // the hunter, on the arc's side
        near(f.pose(3).pos, [arc(3.0), -3.0, z]); // the mage
        near(f.pose(5).pos, [103.0, 0.75, z]);
        near(f.pose(6).pos, [103.0, -0.75, z]);
        near(f.pose(7).pos, [106.0, 0.75, z]);
        near(f.pose(8).pos, [106.0, -0.75, z]);
        // The party faces the enemy front row's middle; the enemy faces the party.
        for party in 0..5 {
            let pose = f.pose(party);
            let toward = (0.0 - pose.pos[1])
                .atan2(103.0 - pose.pos[0])
                .rem_euclid(TAU);
            assert!((pose.yaw - toward).abs() < 1e-4, "{party}: {pose:?}");
        }
        assert!(f.pose(2).yaw.abs() < 1e-4);
        for enemy in 5..9 {
            assert!((f.pose(enemy).yaw - PI).abs() < 1e-4);
        }
    }

    /// Every party of 1 to 5 by station, in staging's sorted order.
    fn every_party() -> Vec<Vec<Station>> {
        let all = [
            Station::Tank,
            Station::Melee,
            Station::Healer,
            Station::Ranged,
        ];
        let mut parties: Vec<Vec<Station>> = Vec::new();
        let mut grow: Vec<Vec<Station>> = vec![Vec::new()];
        for _ in 0..5 {
            grow = grow
                .iter()
                .flat_map(|p| {
                    // Non-decreasing, so each mix comes once, sorted as staging sorts it.
                    all.iter()
                        .filter(move |s| p.last().is_none_or(|last| last <= *s))
                        .map(move |s| {
                            let mut q = p.clone();
                            q.push(*s);
                            q
                        })
                })
                .collect();
            parties.extend(grow.iter().cloned());
        }
        parties
    }

    /// How near the segment from `a` to `b` passes `p`, on the floor.
    fn pass(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        (a.0 + t * dx - p.0).hypot(a.1 + t * dy - p.1)
    }

    // [PRES-044] Every party of 1 to 5 in every mix of stations: from each unit on the arc, the line to
    // the enemy front row's middle passes every other party place at a yard or more, so missiles fly
    // clear of the party; and the healer behind the tank has as clear a line to it.
    #[test]
    fn the_arc_has_clear_lines_and_the_healer_sees_the_tank() {
        let target = (ROW_OFFSET, 0.0);
        let parties = every_party();
        assert_eq!(parties.len(), 125, "mixes of 1 to 5 from 4 stations");
        for stations in parties {
            let places = party_places(&stations, None);
            for (i, &from) in places.iter().enumerate() {
                // The tank and the melee, at the enemy's sides, are not the back.
                if from == TANK_PLACE || from.0 > 0.0 {
                    continue;
                }
                // The healer behind the tank: its line is to the tank (D3), when there is one.
                if from == HEALER_PLACE {
                    if stations.contains(&Station::Tank) {
                        for (j, &other) in places.iter().enumerate() {
                            if i != j && other != TANK_PLACE {
                                let gap = pass(from, TANK_PLACE, other);
                                assert!(
                                    gap >= 1.0,
                                    "{stations:?}: the healer's line passes {other:?} at {gap}"
                                );
                            }
                        }
                    }
                    continue;
                }
                for (j, &other) in places.iter().enumerate() {
                    if i != j {
                        let gap = pass(from, target, other);
                        assert!(
                            gap >= 1.0,
                            "{stations:?}: {from:?}'s line passes {other:?} at {gap}"
                        );
                    }
                }
            }
        }
    }

    // [PRES-044] Only the first tank and the first healer stand on the centre line; a party with
    // neither has nobody on it.
    #[test]
    fn only_the_tank_and_the_healer_stand_on_the_centre_line() {
        for stations in every_party() {
            let places = party_places(&stations, None);
            let first_healer = stations.iter().position(|s| *s == Station::Healer);
            for (i, place) in places.iter().enumerate() {
                let first_tank = i == 0 && stations[0] == Station::Tank;
                assert_eq!(
                    place.1.abs() < 0.5,
                    first_tank || first_healer == Some(i),
                    "{stations:?}: {i} at {place:?}"
                );
            }
        }
    }

    /// A lattice as `path-author` bakes it (13 across), each row at its own height.
    fn lattice(heights: [f32; 4]) -> idle_render::ArenaFloor {
        idle_render::ArenaFloor {
            forward: vec![-6.0, -3.0, 3.0, 6.0],
            left: (0..13u8).map(|j| 4.5 - 0.75 * f32::from(j)).collect(),
            z: heights.iter().map(|z| vec![*z; 13]).collect(),
        }
    }

    // [PRES-043] An arena clear only 1.5 yards either side squeezes every party lateral by 1.5 / 4.5, so
    // nobody stands past it, and every place stands on the baked lattice, none at the origin's height.
    #[test]
    fn a_narrow_arena_squeezes_the_formation() {
        let arena = ArenaOverride {
            segment: 0,
            origin: [100.0, 0.0, 30.0],
            facing: 0.0,
            floor: Some(lattice([32.0, 31.0, 29.0, 28.0])),
            clear_left: Some(1.5),
        };
        let mut f = fixture(vec![arena]);
        f.in_fight(4);
        let wide = party_places(&[Station::Melee], None)[0].1;
        let squeezed = party_places(&[Station::Melee], Some(1.5))[0].1;
        assert!((squeezed - wide * 1.5 / 4.5).abs() < 1e-5);
        for party in 0..5 {
            let pos = f.pose(party).pos;
            assert!(pos[1].abs() <= 1.5 + 1e-4, "{party}: {pos:?}");
            assert!(
                (pos[2] - 30.0).abs() > 0.5,
                "{party} on the lattice: {pos:?}"
            );
        }
        near(f.pose(2).pos, [98.0, 0.0, 31.0]);
        near(f.pose(4).pos, [101.5, -1.25, 29.0]);
    }

    // [PRES-043] The widest places, feet and heads, are inside the wide shot's 16:9 frame through the
    // client's 44.1° lens, on a full arena.
    #[test]
    fn formation_fits_the_wide_shot() {
        let arena = ArenaOverride {
            segment: 0,
            origin: [0.0, 0.0, 0.0],
            facing: 0.7,
            floor: None,
            clear_left: None,
        };
        let (poses, camera) = arena_places(&arena);
        let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let unit = |a: [f32; 3]| {
            let l = dot(a, a).sqrt();
            [a[0] / l, a[1] / l, a[2] / l]
        };
        let ahead = unit(sub(camera.look_at, camera.pos));
        let side = unit([ahead[1], -ahead[0], 0.0]);
        let up = [
            side[1] * ahead[2] - side[2] * ahead[1],
            side[2] * ahead[0] - side[0] * ahead[2],
            side[0] * ahead[1] - side[1] * ahead[0],
        ];
        let half_v = (camera.fov_deg / 2.0).to_radians();
        let half_h = (half_v.tan() * 16.0 / 9.0).atan();
        // The tour's party, and the widest places any party takes.
        let mut places: Vec<[f32; 3]> = poses[..5].iter().map(|p| p.pos).collect();
        for &(forward, left) in &MELEE_PLACES {
            places.push(offset(arena.origin, arena.facing, forward, left));
        }
        for left in ARC_LATERAL {
            let forward = -(ARC_RADIUS * ARC_RADIUS - left * left).sqrt();
            places.push(offset(arena.origin, arena.facing, forward, left));
        }
        for (forward, left) in [FIFTH_BACK, HEALER_PLACE] {
            places.push(offset(arena.origin, arena.facing, forward, left));
        }
        for feet in places {
            for p in [feet, [feet[0], feet[1], feet[2] + 2.0]] {
                let v = sub(p, camera.pos);
                let depth = dot(v, ahead);
                let h = dot(v, side).atan2(depth).abs();
                let vert = dot(v, up).atan2(depth).abs();
                assert!(
                    h < half_h && vert < half_v,
                    "{p:?}: {h} of {half_h}, {vert} of {half_v}"
                );
            }
        }
    }

    // [PRES-043] A segment's arena takes the fight, facing its way, and a stand-in path falls back on where
    // the party is. Its camera goes with it.
    #[test]
    fn an_arena_takes_the_fight_and_the_camera() {
        let arena = ArenaOverride {
            segment: 0,
            origin: [10.0, 20.0, 30.0],
            facing: PI / 2.0,
            floor: None,
            clear_left: None,
        };
        let mut f = fixture(vec![arena.clone()]);
        f.in_fight(1);
        near(f.pose(2).pos, [10.0, 18.0, 30.0]);
        near(f.pose(5).pos, [10.0, 23.0, 30.0]);
        let camera = f.log.calls().into_iter().rev().find_map(|call| match call {
            RenderCall::SetCamera { pose, blend_secs } => Some((pose, blend_secs)),
            _ => None,
        });
        let (pose, blend) = camera.expect("the wide shot");
        near(pose.pos, [10.0, 4.0, 37.0]);
        near(pose.look_at, [10.0, 20.0, 31.0]);
        assert!((pose.fov_deg - 44.1).abs() < 1e-4, "the client's lens");
        assert!(blend.abs() < f32::EPSILON, "under the swirl, at once");

        let other_segment = ArenaOverride {
            segment: 7,
            ..arena
        };
        let mut f = fixture(vec![other_segment]);
        f.in_fight(1);
        near(f.pose(2).pos, [98.0, 0.0, 5.0]);
    }

    // [PRES-118] [PRES-043] A run's preparation stages at the muster point, the entrance segment's arena,
    // facing its way, however far it is from the path start; with none, at the path start.
    #[test]
    fn a_preparation_stages_at_the_muster_point() {
        let preparation = EventKind::CombatStarted {
            pack: String::new(),
            units: units(0),
            prepare: true,
        };
        let muster = ArenaOverride {
            segment: 0,
            origin: [10.0, 20.0, 30.0],
            facing: PI / 2.0,
            floor: None,
            clear_left: None,
        };
        let mut f = fixture_at(vec![muster], (0, 0));
        f.send(&preparation);
        f.advance(SWIRL_SECS);
        assert!(f.fight.fight.as_ref().is_some_and(|fight| fight.prepare));
        near(f.pose(2).pos, [10.0, 18.0, 30.0]);
        for unit in 0..5 {
            let at = f.pose(unit).pos;
            let off = (at[0] - 10.0).hypot(at[1] - 20.0);
            assert!(
                off < 10.0,
                "unit {unit} stands at the muster point, not {at:?}"
            );
        }

        let mut f = fixture_at(Vec::new(), (0, 0));
        f.send(&preparation);
        f.advance(SWIRL_SECS);
        near(f.pose(2).pos, [-2.0, 0.0, 5.0]);
    }

    // [PRES-043] Rows stand on the arena's baked floor, and of a segment's arenas the fight takes the one
    // nearest the party.
    #[test]
    fn rows_stand_on_the_baked_floor_of_the_nearest_arena() {
        let floor = idle_render::ArenaFloor {
            forward: vec![-6.0, -3.0, 3.0, 6.0],
            left: vec![1.5, 0.0, -1.5],
            z: vec![vec![32.0; 3], vec![31.0; 3], vec![29.0; 3], vec![28.0; 3]],
        };
        let far = ArenaOverride {
            segment: 0,
            origin: [10.0, 20.0, 30.0],
            facing: PI / 2.0,
            floor: Some(floor.clone()),
            clear_left: None,
        };
        let close = ArenaOverride {
            origin: [90.0, 0.0, 30.0],
            facing: 0.0,
            ..far.clone()
        };
        let mut f = fixture(vec![far, close]);
        f.in_fight(1);
        near(f.pose(2).pos, [88.0, 0.0, 31.0]);
        near(f.pose(5).pos, [93.0, 0.0, 29.0]);
    }

    // §3.5: the swirl hides the move. Nothing moves until it covers the screen, and it clears after.
    #[test]
    fn the_swirl_covers_the_move_and_clears() {
        let mut f = fixture(Vec::new());
        assert!(f.fight.cover_alpha().abs() < f32::EPSILON);
        let before = f.mark();
        f.start_fight(units(2));
        let spawned = f.since(before);
        // Enemies come, but out of view, and nobody has moved.
        assert_eq!(
            spawned
                .iter()
                .filter(|c| matches!(c, RenderCall::Spawn { .. }))
                .count(),
            2
        );
        assert!(!spawned.iter().any(|c| matches!(
            c,
            RenderCall::SetPose { .. }
                | RenderCall::SetCamera { .. }
                | RenderCall::SetVisible { visible: true, .. }
        )));
        assert!(
            f.fight.cover_alpha().abs() < f32::EPSILON,
            "it starts clear"
        );

        f.advance(SWIRL_SECS * 0.25);
        assert!((f.fight.cover_alpha() - 0.5).abs() < 0.01);
        assert!(
            !f.since(before)
                .iter()
                .any(|c| matches!(c, RenderCall::SetCamera { .. }))
        );

        f.advance(SWIRL_SECS * 0.25);
        let staged = f.since(before);
        assert!(
            staged
                .iter()
                .any(|c| matches!(c, RenderCall::SetCamera { .. }))
        );
        assert_eq!(
            staged
                .iter()
                .filter(|c| matches!(c, RenderCall::SetPose { .. }))
                .count(),
            7,
            "everyone, once"
        );
        assert_eq!(
            staged
                .iter()
                .filter(|c| matches!(c, RenderCall::SetVisible { visible: true, .. }))
                .count(),
            2,
            "both enemies"
        );
        f.advance(SWIRL_SECS * 0.25);
        assert!((f.fight.cover_alpha() - 0.5).abs() < 0.01);
        f.advance(SWIRL_SECS * 0.25);
        assert!(f.fight.cover_alpha().abs() < f32::EPSILON, "and it clears");
    }

    // §3.6: a cast holds its loop through a hit, and its one-shot ends it. A proc in the middle of it plays
    // nothing, and an instant goes straight to its one-shot.
    #[test]
    fn a_cast_holds_until_it_resolves() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let healer = f.model(0);

        let mark = f.mark();
        f.send(&cast(0, "ability:paladin.flash_of_light"));
        f.send(&hit(0));
        f.send(&used(0, "ability:paladin.holy_shield_burn"));
        f.send(&used(0, "ability:warrior.strike"));
        assert_eq!(
            anims(&f.since(mark)),
            vec![(healer, AnimationId::READY_SPELL_DIRECTED, true)]
        );
        let mark = f.mark();
        f.send(&used(0, "ability:paladin.flash_of_light"));
        assert_eq!(
            anims(&f.since(mark)),
            vec![(healer, AnimationId::SPELL_CAST_DIRECTED, false)]
        );

        let mark = f.mark();
        f.send(&cast(0, "ability:paladin.flash_of_light"));
        f.send(&EventKind::CastInterrupted { unit: UnitId(0) });
        assert_eq!(
            anims(&f.since(mark)),
            vec![
                (healer, AnimationId::READY_SPELL_DIRECTED, true),
                (healer, AnimationId::STAND, true)
            ]
        );

        let mark = f.mark();
        f.send(&used(0, "ability:warrior.strike"));
        assert_eq!(
            anims(&f.since(mark)),
            vec![(healer, AnimationId::ATTACK_UNARMED, false)],
            "nothing in its hands here"
        );
    }

    fn cast_parts(calls: &[RenderCall]) -> Vec<(ModelHandle, CastPart)> {
        calls
            .iter()
            .filter_map(|call| match call {
                RenderCall::CastVisual { model, part, .. } => Some((*model, *part)),
                _ => None,
            })
            .collect()
    }

    // Task 4.8.2, §3.6: a cast holds its visual on the caster however it ends, by its spell going,
    // which also releases one, by an interrupt or by the caster's death.
    #[test]
    fn a_cast_holds_its_visual_until_it_ends() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let healer = f.model(0);
        let heal = "ability:paladin.flash_of_light";

        let mark = f.mark();
        f.send(&cast(0, heal));
        let calls = f.since(mark);
        assert_eq!(cast_parts(&calls), vec![(healer, CastPart::Hold)]);
        assert_eq!(stops(&calls), 0);
        assert_eq!(fx_live(&f), 1);

        let mark = f.mark();
        f.send(&used(0, heal));
        let calls = f.since(mark);
        assert_eq!(cast_parts(&calls), vec![(healer, CastPart::Release)]);
        assert_eq!(stops(&calls), 1);

        for end in [EventKind::CastInterrupted { unit: UnitId(0) }, died(0)] {
            let mark = f.mark();
            f.send(&cast(0, heal));
            f.send(&end);
            let calls = f.since(mark);
            assert_eq!(
                cast_parts(&calls),
                vec![(healer, CastPart::Hold)],
                "{end:?}"
            );
            assert_eq!(stops(&calls), 1, "{end:?}");
        }
        // The dead cast nothing more.
        let mark = f.mark();
        f.send(&cast(0, heal));
        assert_eq!(cast_parts(&f.since(mark)), vec![]);
    }

    // [PRES-013] Task 5.4.4, §3.6: a cast names the models its spell reaches, in the sim's order, so
    // an engine can run a beam through them: the hold from `CastStarted`'s targets, the release from
    // `AbilityUsed`'s, the caster left out of both.
    #[test]
    fn a_cast_names_the_models_it_reaches() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let shaman = f.model(0);
        let (tank, other, enemy) = (f.model(2), f.model(1), f.model(5));
        let heal = "ability:shaman.chain_heal";
        let fx = Visuals::of(db()).ability(heal).cloned().expect("a visual");
        let targets = |ids: &[u32]| ids.iter().map(|id| UnitId(*id)).collect::<Vec<_>>();

        let mark = f.mark();
        f.send(&EventKind::CastStarted {
            unit: UnitId(0),
            ability: heal.to_owned(),
            targets: targets(&[2, 0, 1]),
            ends_at: Tick(99),
        });
        f.send(&EventKind::AbilityUsed {
            unit: UnitId(0),
            ability: heal.to_owned(),
            targets: targets(&[2, 1, 0]),
        });
        let calls: Vec<RenderCall> = f
            .since(mark)
            .into_iter()
            .filter(|call| matches!(call, RenderCall::CastVisual { .. }))
            .collect();
        assert_eq!(
            calls,
            vec![
                RenderCall::CastVisual {
                    model: shaman,
                    fx: fx.clone(),
                    part: CastPart::Hold,
                    targets: vec![tank, other],
                },
                RenderCall::CastVisual {
                    model: shaman,
                    fx,
                    part: CastPart::Release,
                    targets: vec![tank, other],
                },
            ]
        );

        // A bolt at the enemy names it; a spell on oneself names nobody.
        let mark = f.mark();
        f.send(&EventKind::AbilityUsed {
            unit: UnitId(0),
            ability: heal.to_owned(),
            targets: targets(&[5]),
        });
        f.send(&cast(0, heal));
        let reached: Vec<Vec<ModelHandle>> = f
            .since(mark)
            .into_iter()
            .filter_map(|call| match call {
                RenderCall::CastVisual { targets, .. } => Some(targets),
                _ => None,
            })
            .collect();
        assert_eq!(reached, vec![vec![enemy], vec![]]);
    }

    // §3.6: a hit flinches, unless it took nothing off, or killed, or the target is already down.
    #[test]
    fn a_hit_flinches_the_living() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let tank = f.model(2);
        let mark = f.mark();
        f.send(&hit(2));
        assert_eq!(
            anims(&f.since(mark)),
            vec![(tank, AnimationId::COMBAT_WOUND, false)]
        );

        let mark = f.mark();
        let absorbed = EventKind::Damage {
            source: UnitId(5),
            target: UnitId(2),
            amount: 0,
            school: idle_content::common::School::Physical,
            crit: false,
            absorbed: 10,
            overkill: 0,
            hp: 50,
        };
        f.send(&absorbed);
        let killing = EventKind::Damage {
            source: UnitId(5),
            target: UnitId(2),
            amount: 60,
            school: idle_content::common::School::Physical,
            crit: false,
            absorbed: 0,
            overkill: 10,
            hp: 0,
        };
        f.send(&killing);
        assert_eq!(anims(&f.since(mark)), Vec::new());

        f.send(&died(2));
        let mark = f.mark();
        f.send(&hit(2));
        f.send(&used(2, "ability:warrior.strike"));
        assert_eq!(anims(&f.since(mark)), Vec::new(), "a body does nothing");
    }

    // §3.6, §3.3: Death holds until the raise, and the raise is a one-shot that returns to Stand. A body
    // goes back to the walk on its feet.
    #[test]
    fn a_body_falls_and_is_raised() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let tank = f.model(2);
        let mark = f.mark();
        f.send(&died(2));
        f.send(&ended(true));
        f.send(&EventKind::UnitResurrected {
            unit: UnitId(2),
            hp: 50,
        });
        let calls = anims(&f.since(mark));
        assert_eq!(calls[0], (tank, AnimationId::DEATH, false));
        assert_eq!(
            *calls.last().expect("calls"),
            (tank, AnimationId::RISE, false)
        );
        assert!(
            !calls[1..calls.len() - 1].iter().any(|(m, ..)| *m == tank),
            "no roar from the floor: {calls:?}"
        );
    }

    // §3.6: the party roars at a win, and the enemy, and the dead, do not. A held cast lets go. No roar on a
    // loss, and the screen fades.
    #[test]
    fn a_fight_ends_in_a_roar_or_a_fade() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        f.send(&cast(0, "ability:paladin.flash_of_light"));
        f.send(&cast(5, "ability:warrior.strike"));
        f.send(&died(1));
        let mark = f.mark();
        f.send(&ended(true));
        let calls = anims(&f.since(mark));
        let roars = [0, 2, 3, 4].map(|unit| (f.model(unit), AnimationId::BATTLE_ROAR, false));
        for roar in roars {
            assert!(calls.contains(&roar), "{calls:?}");
        }
        assert_eq!(
            calls
                .iter()
                .filter(|(_, anim, _)| *anim == AnimationId::BATTLE_ROAR)
                .count(),
            4
        );
        assert!(calls.contains(&(f.model(5), AnimationId::STAND, true)));
        assert!(f.fight.cover_alpha().abs() < f32::EPSILON);

        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let mark = f.mark();
        f.send(&ended(false));
        assert!(
            !anims(&f.since(mark))
                .iter()
                .any(|c| c.1 == AnimationId::BATTLE_ROAR)
        );
        assert!(
            f.fight.cover_alpha().abs() < f32::EPSILON,
            "it starts clear"
        );
        f.advance(DEFEAT_FADE_SECS);
        assert!((f.fight.cover_alpha() - DEFEAT_ALPHA).abs() < 0.01);
        f.advance(100.0);
        assert!(
            (f.fight.cover_alpha() - DEFEAT_ALPHA).abs() < 0.01,
            "and stays for the summary"
        );
    }

    // §3.6: a run off-screen, in the direction it faced from, then out of view. A win does not wait for the
    // legs to finish. A raise brings it back to its mark.
    #[test]
    fn a_unit_flees_off_screen() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let enemy = f.model(5);
        let mark_before = f.pose(5);
        let mark = f.mark();
        f.send(&EventKind::UnitFled { unit: UnitId(5) });
        let calls = f.since(mark);
        assert_eq!(anims(&calls), vec![(enemy, AnimationId::RUN, true)]);
        let RenderCall::SetPose {
            pose, tween_secs, ..
        } = calls[1]
        else {
            panic!("{calls:?}");
        };
        assert!(tween_secs > 0.0);
        near(
            pose.pos,
            [
                mark_before.pos[0] + FLEE_YARDS,
                mark_before.pos[1],
                mark_before.pos[2],
            ],
        );
        assert!(pose.yaw.abs() < 1e-4, "it turned to run");

        let mark = f.mark();
        f.advance(FLEE_SECS - 0.1);
        assert!(f.since(mark).is_empty());
        f.advance(0.2);
        assert_eq!(
            f.since(mark),
            vec![RenderCall::SetVisible {
                model: enemy,
                visible: false
            }]
        );

        let mark = f.mark();
        f.send(&EventKind::UnitResurrected {
            unit: UnitId(5),
            hp: 10,
        });
        let calls = f.since(mark);
        assert!(calls.contains(&RenderCall::SetVisible {
            model: enemy,
            visible: true
        }));
        assert!(calls.contains(&RenderCall::SetPose {
            model: enemy,
            pose: mark_before,
            tween_secs: 0.0
        }));

        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let enemy = f.model(5);
        f.send(&EventKind::UnitFled { unit: UnitId(5) });
        let mark = f.mark();
        f.send(&ended(true));
        assert!(f.since(mark).contains(&RenderCall::SetVisible {
            model: enemy,
            visible: false
        }));
    }

    // Spec 13's reinforcements: out of view until `UnitActivated`, whatever the swirl is doing.
    #[test]
    fn a_reinforcement_waits_out_of_view() {
        let mut f = fixture(Vec::new());
        let mut cast = units(2);
        let held = cast.pop().expect("a unit");
        let view = |spawn: &UnitSpawn, status| CombatUnitView {
            spawn: spawn.clone(),
            status,
            atb: 0,
            cast: None,
            xp: None,
            auras: Vec::new(),
        };
        let mut views: Vec<_> = cast.iter().map(|s| view(s, UnitStatus::Active)).collect();
        views.push(view(&held, UnitStatus::Inactive));
        f.fight.load(
            &CombatView {
                pack: None,
                started: Tick(1),
                atb_full: 100,
                units: views,
            },
            &mut f.walk,
            db(),
            f.renderer.as_mut(),
        );
        let model = f.model(6);
        let calls = f.log.calls();
        let last = calls.iter().rev().find_map(|call| match call {
            RenderCall::SetVisible { model: m, visible } if *m == model => Some(*visible),
            _ => None,
        });
        assert_eq!(last, Some(false));
        let mark = f.mark();
        f.send(&EventKind::UnitActivated { unit: UnitId(6) });
        assert_eq!(
            f.since(mark),
            vec![RenderCall::SetVisible {
                model,
                visible: true
            }]
        );
    }

    // [PRES-127] The units with a floating name are the ones the scene shows and that stand: the walk's
    // party, none under the staging swirl, then the fight's bodies in view. A unit that dies or flees is not
    // listed; a raised one is again; a hero left dead for the walk is not; and `--extra-models`' stand-ins
    // never are.
    #[test]
    fn shown_units_follow_visibility() {
        fn names(f: &Fixture) -> Vec<String> {
            f.fight
                .shown_units(&f.walk)
                .iter()
                .map(|unit| unit.name.to_owned())
                .collect()
        }
        let unit_names =
            |ids: &[u32]| -> Vec<String> { ids.iter().map(|id| format!("Unit {id}")).collect() };
        let mut f = fixture(Vec::new());
        f.fight.set_extra_models(2);
        let walkers: Vec<String> = (0..5).map(|slot| format!("Member {slot}")).collect();
        assert_eq!(names(&f), walkers, "the walk's party, by its own names");

        // Units 5 and 6 in front, 7 and 8 behind; 8 comes with no HP.
        let mut cast = units(4);
        cast[8].hp = 0;
        f.start_fight(cast);
        assert!(names(&f).is_empty(), "nothing under the staging swirl");
        f.advance(SWIRL_SECS);
        assert_eq!(
            names(&f),
            unit_names(&[0, 1, 2, 3, 4, 5, 6, 7]),
            "a unit with no HP at the start is down"
        );
        let party_models: Vec<ModelHandle> = f.walk.models().to_vec();
        let shown: Vec<ShownUnit<'_>> = f.fight.shown_units(&f.walk);
        let models: Vec<ModelHandle> = shown.iter().map(|unit| unit.model).collect();
        assert_eq!(
            models[..5],
            party_models[..],
            "a party model is listed once"
        );
        let extras = &f.fight.fight.as_ref().expect("a fight").extras;
        assert_eq!(extras.len(), 2);
        assert!(
            models.iter().all(|model| !extras.contains(model)),
            "no stand-in has a name"
        );
        assert_eq!(shown[4].team, Team::Party);
        assert_eq!(shown[5].team, Team::Enemy);

        f.send(&died(5));
        f.send(&EventKind::UnitFled { unit: UnitId(6) });
        f.send(&died(1));
        assert_eq!(names(&f), unit_names(&[0, 2, 3, 4, 7]));
        f.send(&EventKind::UnitResurrected {
            unit: UnitId(1),
            hp: 10,
        });
        assert_eq!(names(&f), unit_names(&[0, 1, 2, 3, 4, 7]), "raised");

        // A hero down at the fight's end is left out of the walk.
        f.send(&died(3));
        f.send(&died(7));
        f.send(&ended(true));
        assert_eq!(names(&f), unit_names(&[0, 1, 2, 4]));
        f.send(&walking());
        f.advance(SWIRL_SECS);
        let mut left = walkers;
        left.remove(3);
        assert_eq!(names(&f), left, "a hero left dead for the walk has no name");
    }

    // [PRES-127] A reinforcement held back has no name until it comes in.
    #[test]
    fn a_held_reinforcement_has_no_name_until_it_comes() {
        let mut f = fixture(Vec::new());
        let mut cast = units(2);
        let held = cast.pop().expect("a unit");
        let view = |spawn: &UnitSpawn, status| CombatUnitView {
            spawn: spawn.clone(),
            status,
            atb: 0,
            cast: None,
            xp: None,
            auras: Vec::new(),
        };
        let mut views: Vec<_> = cast.iter().map(|s| view(s, UnitStatus::Active)).collect();
        views.push(view(&held, UnitStatus::Inactive));
        f.fight.load(
            &CombatView {
                pack: None,
                started: Tick(1),
                atb_full: 100,
                units: views,
            },
            &mut f.walk,
            db(),
            f.renderer.as_mut(),
        );
        let named = |f: &Fixture| {
            f.fight
                .shown_units(&f.walk)
                .iter()
                .any(|unit| unit.name == "Unit 6")
        };
        assert!(!named(&f));
        f.send(&EventKind::UnitActivated { unit: UnitId(6) });
        assert!(named(&f));
    }

    // [PRES-100] Task 4.4.3's stand-ins: §3.12's 11 models in a 3-creature fight, standing, shown with the
    // enemies under the swirl and gone with them.
    #[test]
    fn stand_ins_make_eleven_and_leave_with_the_fight() {
        let mut f = fixture(Vec::new());
        f.fight.set_extra_models(3);
        let mark = f.mark();
        f.in_fight(3);
        assert_eq!(f.renderer.diagnostics().models, 11);
        let calls = f.since(mark);
        let extras: Vec<ModelHandle> = {
            let fight = f.fight.fight.as_ref().expect("a fight");
            fight.extras.clone()
        };
        assert_eq!(extras.len(), 3);
        for model in &extras {
            assert!(calls.contains(&RenderCall::PlayAnimation {
                model: *model,
                anim: AnimationId::STAND,
                looped: true
            }));
            assert!(calls.contains(&RenderCall::SetVisible {
                model: *model,
                visible: true
            }));
        }

        let mark = f.mark();
        f.send(&ended(true));
        f.advance(10.0);
        f.send(&walking());
        f.advance(SWIRL_SECS);
        assert!(!f.fight.fighting());
        let calls = f.since(mark);
        for model in extras {
            assert!(calls.contains(&RenderCall::Despawn(model)));
        }
        assert_eq!(f.renderer.diagnostics().models, 5, "the party's alone");
    }

    // [PRES-043] [ADR-0047] Back to the walk under the swirl, on the first thing the walk has to say: the
    // enemy gone, the column where it stopped, Run again, chase. Nothing happens before that event.
    #[test]
    fn the_fight_gives_the_party_back() {
        let mut f = fixture(Vec::new());
        let at = f.walk.shown();
        f.in_fight(2);
        let enemies = [f.model(5), f.model(6)];
        let leader = f.model(0);
        let mark = f.mark();
        f.send(&ended(true));
        f.advance(10.0);
        assert!(f.fight.fighting(), "the bodies wait for the walk");
        assert!(f.fight.cover_alpha().abs() < f32::EPSILON);
        assert!(
            !f.since(mark).iter().any(|c| matches!(
                c,
                RenderCall::SetPose { .. }
                    | RenderCall::Despawn(_)
                    | RenderCall::CameraFollowPath { .. }
            )),
            "and the walk leaves them alone"
        );

        let mark = f.mark();
        f.send(&walking());
        assert!(f.fight.fighting());
        f.advance(SWIRL_SECS / 4.0);
        assert!(
            !f.since(mark)
                .iter()
                .any(|c| matches!(c, RenderCall::Despawn(_))),
            "not until it covers"
        );
        f.advance(SWIRL_SECS / 4.0);
        assert!(!f.fight.fighting());
        let calls = f.since(mark);
        for enemy in enemies {
            assert!(calls.contains(&RenderCall::Despawn(enemy)));
        }
        assert!(
            calls
                .iter()
                .any(|c| matches!(c, RenderCall::CameraFollowPath { .. }))
        );
        // Half way up, plus what the event moved it, with a yard or so for its place in the column.
        let pose = calls
            .iter()
            .find_map(|c| match c {
                RenderCall::SetPose { model, pose, .. } if *model == leader => Some(*pose),
                _ => None,
            })
            .expect("the leader is back");
        assert!(f.walk.shown() >= at);
        assert!((pose.pos[0] - f.walk.shown()).abs() < 4.0, "{pose:?}");
        assert!(pose.pos[1].abs() < 1.0, "{pose:?}");

        let mark = f.mark();
        f.send(&EventKind::WalkProgress {
            index: 0,
            progress_bp: 5200,
        });
        assert!(
            anims(&f.since(mark)).contains(&(leader, AnimationId::RUN, true)),
            "they run"
        );
        f.advance(SWIRL_SECS);
        assert!(f.fight.cover_alpha().abs() < f32::EPSILON);
    }

    // A new fight landing on a return still under way finishes the return first, as a hero who ran from the
    // last one would otherwise stay out of view.
    #[test]
    fn a_fight_can_land_on_the_way_back() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let hero = f.model(1);
        f.send(&EventKind::UnitFled { unit: UnitId(1) });
        f.advance(FLEE_SECS);
        f.send(&ended(true));
        f.send(&walking());
        let mark = f.mark();
        f.start_fight(units(1));
        f.advance(SWIRL_SECS);
        assert!(f.since(mark).contains(&RenderCall::SetVisible {
            model: hero,
            visible: true
        }));
    }

    // The way back with nothing walked: the camera still has to leave the wide shot.
    #[test]
    fn the_camera_comes_back_even_if_nobody_moved() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        f.send(&ended(true));
        let mark = f.mark();
        f.send(&EventKind::WalkProgress {
            index: 0,
            progress_bp: 5000,
        });
        f.advance(SWIRL_SECS);
        assert!(!f.fight.fighting());
        assert!(
            f.since(mark)
                .iter()
                .any(|c| matches!(c, RenderCall::CameraFollowPath { .. }))
        );
    }

    // Spec 13's reinforcements, from a real pack: `CombatStarted` does not say, and the pack does.
    #[test]
    fn a_packs_reinforcement_starts_out_of_view() {
        use idle_content::id::kind;
        let (pack, held) = db()
            .table::<kind::Pack>()
            .iter()
            .find_map(|(_, pack)| {
                let at = pack.units.iter().position(|unit| unit.inactive_at_start)?;
                Some((pack.id.as_str().to_owned(), at))
            })
            .expect("a pack with a reinforcement");
        let held = u32::try_from(held).expect("few");
        let mut f = fixture(Vec::new());
        f.send(&EventKind::CombatStarted {
            pack,
            units: units(held + 1),
            prepare: false,
        });
        f.advance(SWIRL_SECS);
        let model = f.model(5 + held);
        let last = f.log.calls().into_iter().rev().find_map(|call| match call {
            RenderCall::SetVisible { model: m, visible } if m == model => Some(visible),
            _ => None,
        });
        assert_eq!(last, Some(false));
    }

    // A pack's sequence: the next fight starts with no walk between, and takes the place of the last.
    #[test]
    fn a_fight_can_follow_a_fight() {
        let mut f = fixture(Vec::new());
        f.in_fight(2);
        let first = [f.model(5), f.model(6)];
        f.send(&ended(true));
        let mark = f.mark();
        f.start_fight(units(1));
        for enemy in first {
            assert!(f.since(mark).contains(&RenderCall::Despawn(enemy)));
        }
        f.advance(SWIRL_SECS);
        assert!(f.fight.fighting());
        assert!(
            f.since(mark)
                .iter()
                .any(|c| matches!(c, RenderCall::SetCamera { .. }))
        );
        assert!(
            !f.since(mark)
                .iter()
                .any(|c| matches!(c, RenderCall::CameraFollowPath { .. }))
        );
    }

    // A fight over before its swirl got half way, as a skip or a slow frame can have it: staged, then back
    // to the walk, in that order, with nothing left behind.
    #[test]
    fn a_short_fight_outruns_its_swirl() {
        let mut f = fixture(Vec::new());
        let mark = f.mark();
        f.start_fight(units(1));
        f.send(&ended(true));
        f.send(&walking());
        f.advance(SWIRL_SECS);
        assert!(!f.fight.fighting());
        let calls = f.since(mark);
        let camera = calls
            .iter()
            .position(|c| matches!(c, RenderCall::SetCamera { .. }));
        let despawn = calls
            .iter()
            .position(|c| matches!(c, RenderCall::Despawn(_)));
        assert!(camera.expect("staged") < despawn.expect("gone"));
    }

    // `no_resurrect`: a hero left dead stays out of view on the walk, and lies in its row next fight. Being
    // raised between fights brings it back.
    #[test]
    fn the_unraised_do_not_walk() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let hero = f.model(1);
        f.send(&died(1));
        f.send(&ended(true));
        let mark = f.mark();
        f.send(&walking());
        f.advance(SWIRL_SECS);
        assert!(f.since(mark).contains(&RenderCall::SetVisible {
            model: hero,
            visible: false
        }));

        let mut cast = units(1);
        cast[1].hp = 0;
        let mark = f.mark();
        f.start_fight(cast);
        f.advance(SWIRL_SECS);
        let calls = f.since(mark);
        assert!(anims(&calls).contains(&(hero, AnimationId::DEATH, false)));
        assert!(calls.contains(&RenderCall::SetVisible {
            model: hero,
            visible: true
        }));

        // The next walk, and this time a raise while walking.
        f.send(&ended(true));
        f.send(&walking());
        f.advance(SWIRL_SECS);
        let mark = f.mark();
        f.send(&EventKind::PartyHpChanged {
            slot: 1,
            hero: None,
            delta: 10,
            hp: 10,
            hp_max: 100,
        });
        assert_eq!(
            f.since(mark),
            vec![
                RenderCall::PlayAnimation {
                    model: hero,
                    anim: AnimationId::STAND,
                    looped: true
                },
                RenderCall::SetVisible {
                    model: hero,
                    visible: true
                }
            ]
        );
    }

    // Spec 10 §3.4: cut, the fight costs no time and no one-shots, and each model still ends as the sim
    // has it. Death and the raise are kept, as a pose, and a flee goes at once.
    #[test]
    fn a_cut_fight_goes_straight_to_its_poses() {
        let mut f = fixture(Vec::new());
        let mark = f.mark();
        f.send_cut(&started(units(2)), true);
        assert!(f.fight.cover_alpha().abs() < f32::EPSILON, "no swirl");
        assert!(
            f.since(mark)
                .iter()
                .any(|c| matches!(c, RenderCall::SetCamera { .. }))
        );
        let (tank, enemy) = (f.model(2), f.model(5));

        let mark = f.mark();
        f.send_cut(&used(2, "ability:warrior.strike"), true);
        f.send_cut(&hit(2), true);
        assert_eq!(anims(&f.since(mark)), Vec::new());

        let mark = f.mark();
        f.send_cut(&died(5), true);
        f.send_cut(&died(2), true);
        f.send_cut(&EventKind::UnitFled { unit: UnitId(6) }, true);
        f.send_cut(&ended(true), true);
        f.send_cut(
            &EventKind::UnitResurrected {
                unit: UnitId(2),
                hp: 50,
            },
            true,
        );
        let calls = f.since(mark);
        let played = anims(&calls);
        assert_eq!(
            played,
            vec![
                (enemy, AnimationId::DEATH, false),
                (tank, AnimationId::DEATH, false),
                (tank, AnimationId::STAND, true)
            ]
        );
        assert!(calls.contains(&RenderCall::SetVisible {
            model: f.model(6),
            visible: false
        }));

        f.send_cut(&walking(), true);
        assert!(!f.fight.fighting(), "back at once");
    }

    // [PRES-023] A save that loads into a fight has no event to say so, and stands as its view says: down,
    // gone, held back, or casting, with no swirl. A hero's body comes from the walk.
    #[test]
    fn a_save_loads_into_a_fight_as_its_view_says() {
        let mut f = fixture(Vec::new());
        let cast = units(3);
        let status = [
            UnitStatus::Active,
            UnitStatus::Dead,
            UnitStatus::Active,
            UnitStatus::Fled,
            UnitStatus::Active,
            UnitStatus::Dead,
            UnitStatus::Inactive,
            UnitStatus::Active,
        ];
        let views = cast
            .iter()
            .zip(status)
            .enumerate()
            .map(|(at, (spawn, status))| CombatUnitView {
                spawn: spawn.clone(),
                status,
                atb: 0,
                cast: (at == 0).then(|| CastView {
                    ability: "ability:paladin.flash_of_light".to_owned(),
                    name: "x".to_owned(),
                    icon: "x".to_owned(),
                    targets: Vec::new(),
                    ends_at: Tick(9),
                }),
                xp: None,
                auras: Vec::new(),
            })
            .collect();
        let mark = f.mark();
        f.fight.load(
            &CombatView {
                pack: None,
                started: Tick(1),
                atb_full: 100,
                units: views,
            },
            &mut f.walk,
            db(),
            f.renderer.as_mut(),
        );
        assert!(f.fight.cover_alpha().abs() < f32::EPSILON);
        let calls = f.since(mark);
        let played = anims(&calls);
        for down in [1, 5] {
            assert!(played.contains(&(f.model(down), AnimationId::DEATH, false)));
        }
        assert!(played.contains(&(f.model(0), AnimationId::READY_SPELL_DIRECTED, true)));
        for gone in [3, 6] {
            let model = f.model(gone);
            let last = calls.iter().rev().find_map(|call| match call {
                RenderCall::SetVisible { model: m, visible } if *m == model => Some(*visible),
                _ => None,
            });
            assert_eq!(last, Some(false), "unit {gone}");
        }
        assert!(
            calls
                .iter()
                .any(|c| matches!(c, RenderCall::SetCamera { .. }))
        );
        assert_eq!(
            calls
                .iter()
                .filter(|c| matches!(c, RenderCall::Spawn { .. }))
                .count(),
            3
        );
    }

    // A party bigger than the walk's, a bad frame time, and events for no one are nobody's panic
    // ([PRES-013]).
    #[test]
    fn odd_input_is_harmless() {
        let mut f = fixture(Vec::new());
        f.send(&died(0));
        f.send(&hit(99));
        f.send(&used(99, "ability:warrior.strike"));
        f.send(&cast(99, "ability:warrior.strike"));
        f.send(&ended(true));
        f.advance(f32::NAN);
        f.advance(-1.0);
        assert!(!f.fight.fighting());

        let mut cast = units(1);
        cast.push(spawn(9, Team::Party, Row::Front, 40, "spec:no.such"));
        f.start_fight(cast);
        f.advance(f32::INFINITY);
        f.advance(SWIRL_SECS);
        assert!(f.fight.fighting());
        f.send(&used(5, "ability:no.such"));
        f.send(&cast_no_such());
        f.fight.end(f.renderer.as_mut());
        assert!(!f.fight.fighting());
    }

    fn cast_no_such() -> EventKind {
        cast(5, "not an id at all")
    }

    fn crit(target: u32, amount: u32) -> EventKind {
        EventKind::Damage {
            source: UnitId(2),
            target: UnitId(target),
            amount,
            school: idle_content::common::School::Physical,
            crit: true,
            absorbed: 0,
            overkill: 0,
            hp: 1,
        }
    }

    fn cameras(calls: &[RenderCall]) -> Vec<(CameraPose, f32)> {
        calls
            .iter()
            .filter_map(|call| match call {
                RenderCall::SetCamera { pose, blend_secs } => Some((*pose, *blend_secs)),
                _ => None,
            })
            .collect()
    }

    fn wide(f: &Fixture) -> CameraPose {
        f.fight.fight.as_ref().expect("a fight").wide
    }

    // [PRES-041] The basic attack's tag, for combat text's white.
    #[test]
    fn a_basic_attack_is_told_by_its_tag() {
        assert!(is_basic_attack(db(), "ability:warrior.strike"));
        assert!(!is_basic_attack(db(), "ability:mage.fireball"));
        assert!(!is_basic_attack(db(), "not an id"));
    }

    // §3.6: a `cutin` cast goes over its caster's shoulder for 0.6 s, looking at the other side, and then
    // back to the wide shot. A cast with no tag does not, nor does a second cut-in on top of the first.
    #[test]
    fn a_tagged_cast_cuts_in_over_the_shoulder() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        assert!(has_cutin(db(), "ability:mage.flamestrike"));
        assert!(!has_cutin(db(), "ability:mage.fireball"));

        let mark = f.mark();
        f.send(&cast(3, "ability:mage.fireball"));
        assert!(cameras(&f.since(mark)).is_empty(), "no tag, no cut-in");

        // The mage stands on the arc's wide left place, facing the enemy front row's middle; the
        // camera is behind and to the right of its shoulder, looking where it faces.
        let mage = f.pose(3);
        let mark = f.mark();
        f.send(&cast(3, "ability:mage.flamestrike"));
        f.send(&crit(5, 100));
        let shots = cameras(&f.since(mark));
        assert_eq!(shots.len(), 1, "one cut-in at a time: {shots:?}");
        let (pose, blend) = shots[0];
        let [x, y, z] = offset(mage.pos, mage.yaw, -SHOULDER_BACK, -SHOULDER_RIGHT);
        near(pose.pos, [x, y, z + SHOULDER_UP]);
        let [lx, ly, lz] = offset(mage.pos, mage.yaw, SHOULDER_LOOK_AHEAD, 0.0);
        near(pose.look_at, [lx, ly, lz + SHOULDER_LOOK_UP]);
        // Facing the enemy, the look-at lies on the line to the enemy front row's middle.
        let toward = (0.0 - mage.pos[1]).atan2(103.0 - mage.pos[0]);
        assert!((ly - mage.pos[1] - (lx - mage.pos[0]) * toward.tan()).abs() < 1e-3);
        assert!((blend - CUTIN_BLEND_IN).abs() < f32::EPSILON);
        assert!(f.fight.in_cutin());

        let mark = f.mark();
        f.advance(CUTIN_CAST_SECS - 0.05);
        assert!(cameras(&f.since(mark)).is_empty(), "held");
        f.advance(0.1);
        let back = cameras(&f.since(mark));
        assert_eq!(back, vec![(wide(&f), CUTIN_BLEND_OUT)]);
        assert!(!f.fight.in_cutin());
    }

    // §3.6: a crit of a quarter of its target's most HP pushes in on the target for a moment; one short of
    // that does not.
    #[test]
    fn a_big_crit_pushes_in() {
        let mut f = fixture(Vec::new());
        f.in_fight(1);
        let mark = f.mark();
        f.send(&crit(5, 24));
        assert!(cameras(&f.since(mark)).is_empty(), "24 of 100");

        f.send(&crit(5, 25));
        let shots = cameras(&f.since(mark));
        assert_eq!(shots.len(), 1);
        let (pose, blend) = shots[0];
        let target = [103.0, 0.0, 5.0];
        near(pose.look_at, [103.0, 0.0, 6.2]);
        let from = wide(&f).pos;
        let wanted: Vec<f32> = (0..3)
            .map(|i| from[i] + (target[i] - from[i]) * 0.35)
            .collect();
        near(pose.pos, [wanted[0], wanted[1], wanted[2]]);
        assert!((blend - CUTIN_BLEND_IN).abs() < f32::EPSILON);
        f.advance(CUTIN_CRIT_SECS + 0.01);
        assert_eq!(
            cameras(&f.since(mark)).last(),
            Some(&(wide(&f), CUTIN_BLEND_OUT))
        );
    }

    // §3.6: no cut-in when the app says not (above 2×, or lagging), in a cut, under the swirl, or after the
    // fight's end; and the end of a fight takes the camera back from one at once.
    #[test]
    fn cut_ins_hold_off_when_they_should() {
        let mut f = fixture(Vec::new());
        f.start_fight(units(1));
        let mark = f.mark();
        f.send(&cast(3, "ability:mage.flamestrike"));
        f.advance(SWIRL_SECS);
        assert_eq!(
            cameras(&f.since(mark)).len(),
            1,
            "only the wide shot, under the swirl"
        );

        let mark = f.mark();
        f.fight.allow_cutins(false);
        f.send(&cast(3, "ability:mage.flamestrike"));
        f.send(&crit(5, 100));
        f.fight.allow_cutins(true);
        f.send_cut(&cast(3, "ability:mage.flamestrike"), true);
        f.send_cut(&crit(5, 100), true);
        assert!(cameras(&f.since(mark)).is_empty());

        f.send(&crit(5, 100));
        assert!(f.fight.in_cutin());
        let mark = f.mark();
        f.send(&ended(true));
        assert_eq!(cameras(&f.since(mark)), vec![(wide(&f), CUTIN_BLEND_OUT)]);
        assert!(!f.fight.in_cutin());
        f.send(&crit(5, 100));
        f.advance(1.0);
        assert_eq!(cameras(&f.since(mark)).len(), 1, "nothing after the end");
    }

    // Floating text's look-ups: a unit's model while it is in view, and whether the swirl is still staging.
    #[test]
    fn a_units_model_is_found_while_in_view() {
        let mut f = fixture(Vec::new());
        assert!(f.fight.model_of(0).is_none(), "no fight");
        f.start_fight(units(1));
        assert!(f.fight.staging());
        f.advance(SWIRL_SECS);
        assert!(!f.fight.staging());
        assert_eq!(f.fight.model_of(5), Some(f.model(5)));
        f.send(&EventKind::UnitFled { unit: UnitId(5) });
        assert!(f.fight.model_of(5).is_none(), "fled");
        f.send(&died(0));
        assert_eq!(f.fight.model_of(0), Some(f.model(0)), "a body is in view");
        assert!(f.fight.model_of(42).is_none());
    }

    // --- spell and aura visuals (task 4.3.5) ---

    const FIREBALL: &str = "ability:mage.fireball";
    const FIREBALL_DOT: &str = "aura:mage.fireball";

    fn used_on(unit: u32, ability: &str, targets: &[u32]) -> EventKind {
        EventKind::AbilityUsed {
            unit: UnitId(unit),
            ability: ability.to_owned(),
            targets: targets.iter().map(|t| UnitId(*t)).collect(),
        }
    }

    fn aura_event(on: u32, aura: &str, how: &str) -> EventKind {
        let (target, aura) = (UnitId(on), aura.to_owned());
        match how {
            "applied" => EventKind::AuraApplied {
                target,
                aura,
                source: None,
                stacks: 1,
                until: None,
            },
            "refreshed" => EventKind::AuraRefreshed {
                target,
                aura,
                source: None,
                stacks: 2,
                until: None,
            },
            "removed" => EventKind::AuraRemoved { target, aura },
            _ => EventKind::AuraExpired { target, aura },
        }
    }

    type Flight = (SpellVisualRef, [f32; 3], [f32; 3], f32);

    fn flights(calls: &[RenderCall]) -> Vec<Flight> {
        calls
            .iter()
            .filter_map(|call| match call {
                RenderCall::SpawnSpellVisual { fx, from, to, secs } => {
                    Some((fx.clone(), *from, *to, *secs))
                }
                _ => None,
            })
            .collect()
    }

    fn worn(calls: &[RenderCall]) -> Vec<(ModelHandle, SpellVisualRef)> {
        calls
            .iter()
            .filter_map(|call| match call {
                RenderCall::AttachAuraVisual { model, fx } => Some((*model, fx.clone())),
                _ => None,
            })
            .collect()
    }

    fn stops(calls: &[RenderCall]) -> usize {
        calls
            .iter()
            .filter(|call| matches!(call, RenderCall::StopFx(_)))
            .count()
    }

    fn fx_live(f: &Fixture) -> u32 {
        f.renderer.diagnostics().fx
    }

    // [ABIL-033] §3.6: `AbilityUsed` flies the ability's own visual, looked up by the event's id, from the
    // caster's hand to each target's chest, over the time it takes at a bolt's speed.
    #[test]
    fn an_ability_flies_from_hand_to_each_chest() {
        let mut f = fixture(Vec::new());
        f.in_fight(2);
        let hand = f.renderer.anchor(f.model(3), Socket::HandR);
        let chests = [5, 6].map(|unit| f.renderer.anchor(f.model(unit), Socket::Chest));
        let mark = f.mark();
        f.send(&used_on(3, FIREBALL, &[5, 6]));
        let flown = flights(&f.since(mark));
        assert_eq!(flown.len(), 2, "{flown:?}");
        for ((fx, from, to, secs), chest) in flown.into_iter().zip(chests) {
            assert_eq!(fx, SpellVisualRef::visual(67));
            assert_eq!((from, to), (hand, chest));
            let wanted = distance(hand, chest) / MISSILE_YARDS_PER_SEC;
            assert!(
                (secs - wanted).abs() < 1e-5 && secs > 0.0,
                "{secs} {wanted}"
            );
        }

        // No targets: at the caster itself. No visual in content: its school, which the stub colours.
        let mark = f.mark();
        f.send(&used_on(2, "ability:warrior.strike", &[]));
        let own = f.renderer.anchor(f.model(2), Socket::Chest);
        let flown = flights(&f.since(mark));
        assert_eq!(flown.len(), 1);
        assert_eq!(flown[0].0, SpellVisualRef::school("physical"));
        assert_eq!(flown[0].2, own);

        // The renderer's clock: at 4× a flight takes a quarter of the real time.
        f.fight.set_pace(4.0);
        let mark = f.mark();
        f.send(&used_on(3, FIREBALL, &[5]));
        let flown = flights(&f.since(mark));
        let wanted = distance(hand, chests[0]) / MISSILE_YARDS_PER_SEC / 4.0;
        assert!((flown[0].3 - wanted).abs() < 1e-5);
    }

    // Nothing flies on a skip, under the staging swirl, from the dead or the gone, or at the gone, nor
    // once the fight is over.
    #[test]
    fn nothing_flies_where_nobody_would_see_it() {
        let mut f = fixture(Vec::new());
        f.start_fight(units(3));
        let mark = f.mark();
        f.send(&used_on(3, FIREBALL, &[5]));
        assert!(flights(&f.since(mark)).is_empty(), "under the swirl");
        f.advance(SWIRL_SECS);

        let mark = f.mark();
        f.send_cut(&used_on(3, FIREBALL, &[5]), true);
        assert!(flights(&f.since(mark)).is_empty(), "a skip");

        f.send(&EventKind::UnitFled { unit: UnitId(6) });
        f.send(&died(1));
        let mark = f.mark();
        f.send(&used_on(3, FIREBALL, &[6]));
        f.send(&used_on(1, FIREBALL, &[5]));
        f.send(&used_on(99, FIREBALL, &[5]));
        f.send(&used_on(3, "ability:no.such", &[5]));
        assert!(flights(&f.since(mark)).is_empty());

        let mark = f.mark();
        f.send(&used_on(3, FIREBALL, &[6, 7]));
        assert_eq!(flights(&f.since(mark)).len(), 1, "the one still there");

        f.send(&ended(true));
        let mark = f.mark();
        f.send(&used_on(3, FIREBALL, &[5]));
        assert!(flights(&f.since(mark)).is_empty(), "over");
    }

    // [ABIL-033] An aura wears the visual of the ability that applies it, once however often it is
    // applied again, and loses it when it ends either way.
    #[test]
    fn an_aura_wears_its_visual_until_it_ends() {
        let mut f = fixture(Vec::new());
        f.in_fight(2);
        let mark = f.mark();
        f.send(&aura_event(5, FIREBALL_DOT, "applied"));
        f.send(&aura_event(5, FIREBALL_DOT, "refreshed"));
        f.send(&aura_event(6, FIREBALL_DOT, "refreshed"));
        let calls = f.since(mark);
        let fire = SpellVisualRef::visual(67);
        assert_eq!(
            worn(&calls),
            [(f.model(5), fire.clone()), (f.model(6), fire)],
            "a refresh it has not seen wears it too"
        );
        assert_eq!(fx_live(&f), 2);

        let mark = f.mark();
        f.send(&aura_event(5, FIREBALL_DOT, "expired"));
        f.send(&aura_event(6, FIREBALL_DOT, "removed"));
        f.send(&aura_event(6, FIREBALL_DOT, "removed"));
        assert_eq!(stops(&f.since(mark)), 2);
        assert_eq!(fx_live(&f), 0);

        // Nothing in the pack applies it with a visual: its school.
        let visuals = Visuals::of(db());
        let (_, lone) = db()
            .table::<idle_content::id::kind::Aura>()
            .iter()
            .find(|(_, aura)| {
                visuals
                    .aura(aura.id.as_str())
                    .is_some_and(|fx| fx.school_name().is_some())
            })
            .expect("an aura with no visual");
        let mark = f.mark();
        f.send(&aura_event(0, lone.id.as_str(), "applied"));
        f.send(&aura_event(0, "aura:no.such", "applied"));
        let school = crate::tables::fx::school_name(lone.school);
        assert_eq!(
            worn(&f.since(mark)),
            [(f.model(0), SpellVisualRef::school(school))]
        );
    }

    // Task 4.3.5's Done: `fx` back to 0 at the end of a fight, whatever was still on, and a visual that
    // has landed is let go of by the scene as well as the renderer.
    #[test]
    fn fx_comes_back_to_nothing_at_the_fights_end() {
        let mut f = fixture(Vec::new());
        f.in_fight(2);
        f.send(&used_on(3, FIREBALL, &[5, 6]));
        // Two flights, and the cast's release (task 4.8.2), which the scene holds and the renderer counts
        // no longer, as it ends itself.
        assert_eq!((fx_live(&f), f.fight.visuals_held()), (2, 3));
        let hand = f.renderer.anchor(f.model(3), Socket::HandR);
        let longest = [5, 6]
            .map(|unit| distance(hand, f.renderer.anchor(f.model(unit), Socket::Chest)))
            .into_iter()
            .fold(0.0, f32::max)
            / MISSILE_YARDS_PER_SEC;
        f.advance(longest + IMPACT_SECS - 0.01);
        assert_eq!(fx_live(&f), 1, "the farther one still lands");
        f.advance(0.02);
        assert_eq!((fx_live(&f), f.fight.visuals_held()), (0, 0), "landed");

        f.send(&aura_event(0, FIREBALL_DOT, "applied"));
        f.send(&aura_event(5, FIREBALL_DOT, "applied"));
        f.send(&used_on(3, FIREBALL, &[5]));
        f.send(&ended(true));
        assert_eq!(fx_live(&f), 3, "they see the fight out");
        f.send(&walking());
        f.advance(SWIRL_SECS);
        assert!(!f.fight.fighting());
        assert_eq!((fx_live(&f), f.fight.visuals_held()), (0, 0));

        // And on the way out of the run.
        f.in_fight(1);
        f.send(&aura_event(5, FIREBALL_DOT, "applied"));
        f.fight.end(f.renderer.as_mut());
        assert_eq!(fx_live(&f), 0);
    }

    // A save loaded mid-fight wears what the view says each unit has on.
    #[test]
    fn a_loaded_fight_wears_its_auras() {
        let mut f = fixture(Vec::new());
        let aura = |id: &str| idle_sim::snapshot::AuraView {
            aura: id.to_owned(),
            name: "x".to_owned(),
            icon: None,
            kind: idle_content::abilities::AuraKind::Debuff,
            stacks: 1,
            until: None,
        };
        let views = units(1)
            .into_iter()
            .map(|spawn| CombatUnitView {
                auras: if spawn.unit.0 == 5 {
                    vec![aura(FIREBALL_DOT), aura("ability:priest.renew")]
                } else {
                    Vec::new()
                },
                spawn,
                status: UnitStatus::Active,
                atb: 0,
                cast: None,
                xp: None,
            })
            .collect();
        let mark = f.mark();
        f.fight.load(
            &CombatView {
                pack: None,
                started: Tick(1),
                atb_full: 100,
                units: views,
            },
            &mut f.walk,
            db(),
            f.renderer.as_mut(),
        );
        assert_eq!(
            worn(&f.since(mark)),
            [(f.model(5), SpellVisualRef::visual(67))],
            "and nothing for an id that is no aura"
        );
    }
}
