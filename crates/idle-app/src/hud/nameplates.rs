//! Floating unit names (spec 10 §3.6, `[PRES-127]`, `[PRES-100]`): each hero's and each enemy's name over
//! its head in the walk and combat scenes, as the 1.12 client floats a unit's name: hero blue, enemy red, a
//! guild hero's `<Guild>` under it.
//!
//! **Who draws them.** This module always decides who has a name and what it says. A renderer that draws
//! names itself (`draws_names`; wenilla, which draws the client's names in the world at the PlayerName
//! attachment, depth-tested and sized in the world) is handed them by [`send_names`], only on change, and
//! the overlay below hides every node. The overlay is for renderers that do not draw names: the stub.
//!
//! [`Nameplates`] is the model, with no drawing: one [`Plate`] per unit the scenes show now, listed from
//! [`FightScene::shown_units`], the scenes' own record of what they made visible, never from the renderer.
//!
//! **When the head is read.** The list is taken in `Update`, after the scene has played the frame's events
//! ([`list_nameplates`] runs after `scene::play_scene`), so a unit hidden this frame has no name this frame.
//! The heads are read and the nodes placed in `PostUpdate`, before UI layout ([`anchor_nameplates`], then
//! [`draw_nameplates`]): after every `Update` system, a renderer's own included, so each head and the camera's
//! transform it is projected through are from the same frame, every frame, on every executor. A name trails
//! the drawn model by one frame, the same amount every frame, which a following camera hides. Read in
//! `Update`, the head raced wenilla's socket copy and was a frame late on some frames only: running units'
//! names jittered up and down (issue #34 rev 2). A unit that comes into view has its head read the same frame.
//!
//! The drawing is a pool of [`NameplateText`] nodes, made with the run and reused (`[PRES-100]`): node *i*
//! draws plate *i*, and its words are rewritten only when that plate is a different unit or says something
//! else.

use std::collections::BTreeMap;

use bevy::prelude::*;
use idle_render::{ModelHandle, NameTone, Renderer, Socket, UnitName};
use idle_sim::state::Team;

use crate::render::ActiveRenderer;
use crate::saves::prefs::Prefs;
use crate::scene::combat::ShownUnit;
use crate::scene::{CurrentFight, CurrentWalk};
use crate::session::Session;
use crate::states::AppState;
use crate::ui::{NameplateGuild, NameplateName, NameplateText, UiFonts, nameplate_text, theme};

/// Names on screen at once: five heroes and the biggest pack content may field, six (spec 02 §4.5; a
/// reinforcement is one of its pack's units). A test holds it to content.
pub const NAMEPLATE_POOL: usize = 11;

/// Which colour a name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Hero,
    Enemy,
}

impl Side {
    pub const fn of(team: Team) -> Self {
        match team {
            Team::Party => Self::Hero,
            Team::Enemy => Self::Enemy,
        }
    }

    pub const fn colour(self) -> Color {
        match self {
            Self::Hero => theme::NAME_HERO,
            Self::Enemy => theme::NAME_ENEMY,
        }
    }

    /// The port's tone, for a renderer that draws names; its colour is the renderer's.
    pub const fn tone(self) -> NameTone {
        match self {
            Self::Hero => NameTone::Party,
            Self::Enemy => NameTone::Hostile,
        }
    }
}

/// One shown unit's name.
#[derive(Clone, Debug, PartialEq)]
pub struct Plate {
    pub model: ModelHandle,
    pub name: String,
    /// The guild's name, for a guild hero (D3); `None` for a random and an enemy.
    pub guild: Option<String>,
    pub side: Side,
    /// The unit's `Head`, in the port's yards, as of the last read; `None` until its first.
    pub point: Option<[f32; 3]>,
    /// Which plate this is, so a node knows when what it draws has changed. A plate keeps it while its unit
    /// and words stay.
    pub serial: u64,
}

impl Plate {
    /// What a renderer that draws names is handed: the name, then a guild hero's `<Guild>` as a second
    /// line, as the client writes a guild under a name (D3).
    pub fn unit_name(&self) -> UnitName {
        let mut lines = vec![self.name.clone()];
        if let Some(guild) = &self.guild {
            lines.push(format!("<{guild}>"));
        }
        UnitName {
            lines,
            tone: self.side.tone(),
        }
    }
}

/// The names the scenes call for now.
#[derive(Resource, Debug, Default)]
pub struct Nameplates {
    plates: Vec<Plate>,
    serial: u64,
    /// The guild's name, read once with the run: a run cannot rename it.
    guild: Option<String>,
    /// What a renderer that draws names was last handed, per model ([`send_names`]).
    sent: BTreeMap<ModelHandle, UnitName>,
}

impl Nameplates {
    /// The plates, in the scenes' order.
    pub fn plates(&self) -> &[Plate] {
        &self.plates
    }

    /// The plate node `slot` draws, if any: none at all while Settings' *Unit names* is off
    /// (`unit_names`, `[PRES-127]`). The model keeps listing and anchoring either way, so turning names
    /// back on shows them the next frame.
    pub fn drawn(&self, slot: usize, unit_names: bool) -> Option<&Plate> {
        if unit_names {
            self.plates.get(slot)
        } else {
            None
        }
    }

    /// Lists the units shown now, keeping each one's point and serial from the last list while its unit and
    /// words stay. `guild` is the guild's name, which a guild hero's plate carries under its own.
    pub fn list(&mut self, units: &[ShownUnit<'_>], guild: Option<&str>) {
        let unchanged = self.plates.len() == units.len()
            && self.plates.iter().zip(units).all(|(plate, unit)| {
                plate.model == unit.model
                    && plate.name == unit.name
                    && plate.side == Side::of(unit.team)
                    && plate.guild.as_deref() == guild.filter(|_| unit.guild)
            });
        if unchanged {
            return;
        }
        let mut old = std::mem::take(&mut self.plates);
        for unit in units {
            let side = Side::of(unit.team);
            let guild = guild.filter(|_| unit.guild);
            let kept = old.iter().position(|plate| {
                plate.model == unit.model
                    && plate.name == unit.name
                    && plate.side == side
                    && plate.guild.as_deref() == guild
            });
            let plate = if let Some(at) = kept {
                old.swap_remove(at)
            } else {
                self.serial += 1;
                Plate {
                    model: unit.model,
                    name: unit.name.to_owned(),
                    guild: guild.map(str::to_owned),
                    side,
                    point: old
                        .iter()
                        .find(|plate| plate.model == unit.model)
                        .and_then(|plate| plate.point),
                    serial: self.serial,
                }
            };
            self.plates.push(plate);
        }
    }

    /// The names a renderer that draws them should show now, per model: every plate's, through the same
    /// gate as the overlay ([`Nameplates::drawn`]), so none while *Unit names* is off.
    pub fn wanted(&self, unit_names: bool) -> BTreeMap<ModelHandle, UnitName> {
        (0..self.plates.len())
            .filter_map(|slot| self.drawn(slot, unit_names))
            .map(|plate| (plate.model, plate.unit_name()))
            .collect()
    }

    /// Hands a renderer the names that changed since the last call: `set_name(h, Some(..))` for a model
    /// new or changed, `set_name(h, None)` for one that dropped out (`[PRES-127]`, `[PRES-100]`).
    pub fn send(&mut self, renderer: &mut dyn Renderer, unit_names: bool) {
        let wanted = self.wanted(unit_names);
        for (model, name) in &wanted {
            if self.sent.get(model) != Some(name) {
                renderer.set_name(*model, Some(name));
            }
        }
        for model in self.sent.keys() {
            if !wanted.contains_key(model) {
                renderer.set_name(*model, None);
            }
        }
        self.sent = wanted;
    }

    /// Reads each plate's head. In `PostUpdate`, after every `Update` system (see the module doc).
    pub fn anchor(&mut self, renderer: &dyn Renderer) {
        for plate in &mut self.plates {
            plate.point = Some(renderer.anchor(plate.model, Socket::Head));
        }
    }

    pub fn clear(&mut self) {
        self.plates.clear();
    }

    /// The guild's name, for the guild line; `None` with no guild.
    pub fn guild(&self) -> Option<&str> {
        self.guild.as_deref()
    }

    pub fn set_guild(&mut self, guild: Option<String>) {
        self.guild = guild;
    }
}

/// The pool's nodes, with the run.
pub(crate) fn spawn_nameplates(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    session: Option<Res<Session>>,
    mut plates: ResMut<Nameplates>,
) {
    plates.clear();
    // Once per run, so not a snapshot a frame (`[PRES-100]`).
    let guild = session.and_then(|session| session.snapshot().guild.map(|guild| guild.name));
    plates.set_guild(guild);
    for slot in 0..NAMEPLATE_POOL {
        commands.spawn((DespawnOnExit(AppState::Run), nameplate_text(&fonts, slot)));
    }
}

/// Heads for this frame's plates. In `PostUpdate`, after every `Update` system and before UI layout, then
/// [`draw_nameplates`].
pub(crate) fn anchor_nameplates(renderer: Res<ActiveRenderer>, mut plates: ResMut<Nameplates>) {
    plates.anchor(renderer.0.as_ref());
}

/// The units the scenes show, once this frame's events have played. After `scene::play_scene`.
pub(crate) fn list_nameplates(
    walk: Res<CurrentWalk>,
    fight: Res<CurrentFight>,
    mut plates: ResMut<Nameplates>,
) {
    let Some(walk) = walk.0.as_ref() else {
        plates.clear();
        return;
    };
    let units = fight.0.shown_units(walk);
    let guild = plates.guild.take();
    plates.list(&units, guild.as_deref());
    plates.guild = guild;
}

/// Hands this frame's names to a renderer that draws them itself, only those that changed; a renderer that
/// does not gets nothing and the overlay draws them. In `Update`, right after [`list_nameplates`], so a name
/// goes with the frame's list.
pub(crate) fn send_names(
    mut renderer: ResMut<ActiveRenderer>,
    mut plates: ResMut<Nameplates>,
    prefs: Res<Prefs>,
) {
    if !renderer.0.draws_names() {
        return;
    }
    plates.send(renderer.0.as_mut(), prefs.unit_names);
}

/// Each node over its plate's head, through the engine's camera's `GlobalTransform` as of the last
/// propagation, the same frame as the head (`PostUpdate`, after [`anchor_nameplates`], before UI layout;
/// not `TransformHelper`, which would put the camera a frame ahead of the head). With no window there is no viewport, so
/// every node stays hidden; with Settings' *Unit names* off (`Prefs::unit_names`), or on a renderer that
/// draws names itself ([`send_names`]), every node is hidden.
#[allow(
    clippy::type_complexity,
    clippy::too_many_arguments,
    reason = "a Bevy system's parameters"
)]
pub(crate) fn draw_nameplates(
    plates: Res<Nameplates>,
    prefs: Res<Prefs>,
    renderer: Res<ActiveRenderer>,
    ui_scale: Res<UiScale>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut nodes: Query<(&mut NameplateText, &mut Node, &mut Visibility, &Children)>,
    mut names: Query<(&mut Text, &mut TextColor), (With<NameplateName>, Without<NameplateGuild>)>,
    mut guilds: Query<
        (&mut Text, &mut TextColor, &mut Node),
        (
            With<NameplateGuild>,
            Without<NameplateName>,
            Without<NameplateText>,
        ),
    >,
) {
    let camera = cameras.iter().find(|(camera, _)| camera.is_active);
    let overlay = !renderer.0.draws_names();
    for (mut node, mut layout, mut shown, children) in &mut nodes {
        let plate = plates
            .drawn(node.slot, prefs.unit_names)
            .filter(|_| overlay);
        let at = plate.and_then(|plate| {
            let point = Vec3::from_array(renderer.0.scene_point(plate.point?));
            let (camera, transform) = camera?;
            camera.world_to_viewport(transform, point).ok()
        });
        let (Some(plate), Some(at)) = (plate, at) else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        if node.serial != plate.serial {
            let (Some(name_line), Some(guild_line)) = (children.first(), children.get(1)) else {
                continue;
            };
            if let Ok((mut words, mut colour)) = names.get_mut(*name_line) {
                words.0.clear();
                words.0.push_str(&plate.name);
                colour.set_if_neq(TextColor(plate.side.colour()));
            }
            if let Ok((mut words, mut colour, mut line)) = guilds.get_mut(*guild_line) {
                words.0.clear();
                if let Some(guild) = &plate.guild {
                    words.0.push('<');
                    words.0.push_str(guild);
                    words.0.push('>');
                }
                colour.set_if_neq(TextColor(plate.side.colour()));
                // An empty line takes no room, so a name with none sits as low as one with one.
                let display = if plate.guild.is_some() {
                    Display::Flex
                } else {
                    Display::None
                };
                if line.display != display {
                    line.display = display;
                }
            }
            node.serial = plate.serial;
        }
        let scale = ui_scale.0.max(f32::EPSILON);
        let lines = if plate.guild.is_some() {
            theme::FONT_NAMEPLATE + theme::FONT_NAMEPLATE_GUILD
        } else {
            theme::FONT_NAMEPLATE
        };
        let left = px(at.x / scale - theme::NAMEPLATE_WIDTH / 2.0);
        let top = px(at.y / scale - lines - theme::NAMEPLATE_LIFT);
        if layout.left != left {
            layout.left = left;
        }
        if layout.top != top {
            layout.top = top;
        }
        shown.set_if_neq(Visibility::Inherited);
    }
}

/// `AppState::Run` ended.
pub(crate) fn forget_nameplates(mut plates: ResMut<Nameplates>) {
    plates.clear();
    // The run's models go with it, and a renderer drops a despawned model's name.
    plates.sent.clear();
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use idle_content::id::kind;

    use super::*;

    fn unit(model: u32, name: &str, team: Team, guild: bool) -> ShownUnit<'_> {
        ShownUnit {
            model: ModelHandle(model),
            name,
            team,
            guild,
        }
    }

    // [PRES-127] A guild hero's plate carries the guild's name under its own; a random's and an enemy's
    // carry none, and the side picks the colour.
    #[test]
    fn guild_heroes_carry_the_guild_line() {
        let mut plates = Nameplates::default();
        plates.list(
            &[
                unit(1, "Floater", Team::Party, true),
                unit(2, "Random", Team::Party, false),
                unit(3, "Kobold", Team::Enemy, false),
            ],
            Some("The Idle"),
        );
        let lines: Vec<(&str, Option<&str>, Side)> = plates
            .plates()
            .iter()
            .map(|plate| (plate.name.as_str(), plate.guild.as_deref(), plate.side))
            .collect();
        assert_eq!(
            lines,
            vec![
                ("Floater", Some("The Idle"), Side::Hero),
                ("Random", None, Side::Hero),
                ("Kobold", None, Side::Enemy),
            ]
        );
        assert_eq!(Side::Hero.colour(), theme::NAME_HERO);
        assert_eq!(Side::Enemy.colour(), theme::NAME_ENEMY);

        // With no guild, nobody has a guild line.
        plates.list(&[unit(1, "Floater", Team::Party, true)], None);
        assert_eq!(plates.plates()[0].guild, None);
    }

    // [PRES-127] With Settings' Unit names off no node draws a plate, though the plates are still there;
    // back on, every plate is drawn again.
    #[test]
    fn unit_names_off_draws_no_plate() {
        let mut plates = Nameplates::default();
        plates.list(
            &[
                unit(1, "Floater", Team::Party, true),
                unit(2, "Kobold", Team::Enemy, false),
            ],
            Some("The Idle"),
        );
        assert_eq!(plates.plates().len(), 2);
        assert!((0..NAMEPLATE_POOL).all(|slot| plates.drawn(slot, false).is_none()));
        let on: Vec<&str> = (0..NAMEPLATE_POOL)
            .filter_map(|slot| plates.drawn(slot, true))
            .map(|plate| plate.name.as_str())
            .collect();
        assert_eq!(on, ["Floater", "Kobold"]);
    }

    // [PRES-127] [PRES-100] A plate keeps its serial and its head while its unit and words stay, so its node
    // rewrites nothing; a unit that leaves takes its plate, and a new one gets a new serial.
    #[test]
    fn a_nameplate_stays_while_its_unit_does() {
        let mut plates = Nameplates::default();
        let a = unit(1, "A", Team::Party, false);
        let b = unit(2, "B", Team::Enemy, false);
        let c = unit(3, "C", Team::Enemy, false);
        plates.list(&[a, b], None);
        plates.plates[0].point = Some([1.0, 2.0, 3.0]);
        let serials: Vec<u64> = plates.plates().iter().map(|p| p.serial).collect();
        plates.list(&[a, b], None);
        let again: Vec<u64> = plates.plates().iter().map(|p| p.serial).collect();
        assert_eq!(again, serials);
        plates.list(&[a, c], None);
        assert_eq!(plates.plates()[0].serial, serials[0]);
        assert_eq!(plates.plates()[0].point, Some([1.0, 2.0, 3.0]));
        assert!(plates.plates()[1].serial > serials[1]);
        assert_eq!(
            plates.plates()[1].point,
            None,
            "a new unit waits for a read"
        );
        plates.list(&[], None);
        assert!(plates.plates().is_empty());
    }

    // [PRES-127] [PRES-100] The pool holds five heroes and the biggest fight content can field: every unit of
    // its biggest pack, reinforcements included (a summon is a pack's held-back unit).
    #[test]
    fn the_pool_covers_the_largest_fight() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        let db = idle_content::load_dir(path).expect("the base pack");
        let largest = db
            .table::<kind::Pack>()
            .iter()
            .map(|(_, pack)| pack.units.len())
            .max()
            .expect("packs");
        assert!(
            NAMEPLATE_POOL >= 5 + largest,
            "{NAMEPLATE_POOL} nodes for 5 heroes and {largest} enemies"
        );
    }

    /// A whole run in the real app, its names checked against the renderer's calls each frame.
    mod in_the_app {
        use std::collections::BTreeMap;
        use std::path::Path;
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;
        use idle_render::{
            AnimationId, NameTone, Pose, RecordingRenderer, RenderCall, RenderLog, UnitName,
        };
        use idle_sim::Command;
        use idle_sim::state::Speed;

        use super::super::*;
        use crate::screens::Intent;
        use crate::states::RunState;
        use crate::{AppConfig, build};

        /// A model as the renderer's calls have it.
        struct Seen {
            /// The `spawn` call's `nameplate`.
            name: String,
            visible: bool,
            last_anim: Option<AnimationId>,
            /// Spawned while the run was on, so not a screen's studio model.
            in_run: bool,
            studio: bool,
        }

        #[derive(Resource, Default)]
        struct Watch {
            log_read: usize,
            models: BTreeMap<ModelHandle, Seen>,
            /// A `spawn` whose handle the next call naming a new model gives.
            spawned: Option<String>,
            frames_checked: u64,
            plates_seen: u64,
            most: usize,
            guild_lines: u64,
            hero_names: Vec<String>,
            pools: Vec<usize>,
            problems: Vec<String>,
        }

        #[derive(Resource)]
        struct Log(RenderLog);

        fn model_of(call: &RenderCall) -> Option<ModelHandle> {
            match call {
                RenderCall::SetPose { model, .. }
                | RenderCall::PlayAnimation { model, .. }
                | RenderCall::SetVisible { model, .. }
                | RenderCall::SetInFront { model, .. }
                | RenderCall::SetStudio { model, .. }
                | RenderCall::Anchor { model, .. } => Some(*model),
                RenderCall::Despawn(model) => Some(*model),
                _ => None,
            }
        }

        /// At the frame's end: the calls since the last, then, in a run with no swirl staging, every plate
        /// against what the renderer was told.
        #[allow(clippy::too_many_lines, reason = "one frame's whole check")]
        fn frame_ends(
            log: Res<Log>,
            state: Option<Res<State<AppState>>>,
            walk: Res<CurrentWalk>,
            fight: Res<CurrentFight>,
            plates: Res<Nameplates>,
            nodes: Query<&NameplateText>,
            mut watch: ResMut<Watch>,
        ) {
            let in_run = state.is_some_and(|state| *state.get() == AppState::Run);
            let calls = log.0.calls_since(watch.log_read);
            watch.log_read += calls.len();
            for call in &calls {
                if let RenderCall::Spawn { nameplate, .. } = call {
                    watch.spawned = Some(nameplate.clone());
                    continue;
                }
                let Some(model) = model_of(call) else {
                    continue;
                };
                if !watch.models.contains_key(&model) {
                    if let Some(name) = watch.spawned.take() {
                        watch.models.insert(
                            model,
                            Seen {
                                name,
                                visible: true,
                                last_anim: None,
                                in_run,
                                studio: false,
                            },
                        );
                    } else if matches!(call, RenderCall::Anchor { .. }) {
                        watch
                            .problems
                            .push(format!("a head read on {model:?}, which is no model"));
                    }
                }
                let Some(seen) = watch.models.get_mut(&model) else {
                    continue;
                };
                match call {
                    RenderCall::SetVisible { visible, .. } => seen.visible = *visible,
                    RenderCall::PlayAnimation { anim, .. } => seen.last_anim = Some(*anim),
                    RenderCall::SetStudio { studio, .. } => seen.studio = studio.is_some(),
                    RenderCall::Despawn(_) => {
                        watch.models.remove(&model);
                    }
                    _ => {}
                }
            }
            if !in_run {
                return;
            }
            let pool = nodes.iter().count();
            if watch.pools.last() != Some(&pool) {
                watch.pools.push(pool);
            }
            let Some(walk) = walk.0.as_ref() else {
                return;
            };
            if fight.0.staging() {
                if !plates.plates().is_empty() {
                    watch.problems.push("names under the swirl".to_owned());
                }
                return;
            }
            watch.frames_checked += 1;
            watch.plates_seen += plates.plates().len() as u64;
            watch.most = watch.most.max(plates.plates().len());
            let mut problems = Vec::new();
            for plate in plates.plates() {
                match watch.models.get(&plate.model) {
                    None => problems.push(format!("{:?} has a plate and no model", plate.name)),
                    Some(seen) if !seen.visible => {
                        problems.push(format!("{:?} named while hidden", plate.name));
                    }
                    Some(seen) if seen.last_anim == Some(AnimationId::DEATH) => {
                        problems.push(format!("{:?} named while down", plate.name));
                    }
                    Some(seen) if seen.name != plate.name => {
                        problems.push(format!("{:?} is {:?}", plate.name, seen.name));
                    }
                    Some(_) => {}
                }
                if plate.guild.is_some() {
                    watch.guild_lines += 1;
                    if plate.side != Side::Hero {
                        problems.push(format!("{:?} is no hero with a guild", plate.name));
                    }
                }
                if plate.side == Side::Hero && !watch.hero_names.contains(&plate.name) {
                    watch.hero_names.push(plate.name.clone());
                }
            }
            let party = walk.models();
            for (model, seen) in &watch.models {
                // A fleeing enemy runs off in view, and has no name.
                let fleeing = !party.contains(model) && seen.last_anim == Some(AnimationId::RUN);
                let standing = seen.visible
                    && seen.in_run
                    && !seen.studio
                    && seen.last_anim != Some(AnimationId::DEATH)
                    && !fleeing;
                if standing && !plates.plates().iter().any(|plate| plate.model == *model) {
                    problems.push(format!("{:?} shown with no name", seen.name));
                }
            }
            let mut models: Vec<ModelHandle> =
                plates.plates().iter().map(|plate| plate.model).collect();
            models.sort_unstable();
            models.dedup();
            if models.len() != plates.plates().len() {
                problems.push("a model named twice".to_owned());
            }
            watch.problems.extend(problems);
        }

        fn command(text: &str) -> Command {
            serde_json::from_str(text).expect("the command parses")
        }

        fn issue(app: &mut App, command: Command) {
            app.world_mut().write_message(Intent::Issue(command));
            app.update();
            app.update();
        }

        fn until(app: &mut App, what: &str, done: impl Fn(&App) -> bool) {
            for _ in 0..40_000 {
                if done(app) {
                    return;
                }
                app.update();
            }
            panic!("never: {what}");
        }

        fn app_state(app: &App) -> AppState {
            *app.world().resource::<State<AppState>>().get()
        }

        fn run_state(app: &App) -> Option<RunState> {
            app.world()
                .get_resource::<State<RunState>>()
                .map(|state| *state.get())
        }

        /// From a fresh app to a Ragefire Chasm run at 2×, a guild member along; the guild's name.
        fn start_a_run(app: &mut App) -> String {
            app.finish();
            app.cleanup();

            until(app, "the main menu", |app| {
                app_state(app) == AppState::MainMenu
            });
            app.world_mut().write_message(Intent::NewGame);
            app.update();
            app.update();
            until(app, "hero creation", |app| {
                app_state(app) == AppState::HeroCreation
            });
            issue(
                app,
                command(
                    r#"{ "CreateHero": {
                        "name": "Namer", "race": "race:undead", "class": "class:priest",
                        "spec": "spec:priest.holy",
                        "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
                    } }"#,
                ),
            );
            issue(app, Command::SetAutoPick { enabled: true });
            let starter = app
                .world()
                .resource::<Session>()
                .pending_choice()
                .expect("the starter trait")
                .id;
            issue(
                app,
                Command::ResolveChoice {
                    choice: starter,
                    option: 0,
                    payload: None,
                },
            );
            until(app, "the hub", |app| app_state(app) == AppState::Hub);
            let guild = app
                .world()
                .resource::<Session>()
                .snapshot()
                .guild
                .expect("a guild")
                .name;
            issue(app, Command::SetSpeed { speed: Speed::X2 });
            issue(
                app,
                command(
                    r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
                ),
            );
            guild
        }

        // [PRES-127] A whole Ragefire Chasm run at 2×, checked each frame against the renderer's calls: every
        // plate's model is shown, standing, and named as its `spawn` named it; every unit model the run shows
        // and that stands has a plate, once; nothing is named under the staging swirl; the guild hero's plate
        // has the guild line and nobody else's does; and the pool keeps its size.
        #[test]
        fn a_whole_run_names_exactly_what_is_shown() {
            let recording = RecordingRenderer::new();
            let log = recording.log();
            let mut app = build(AppConfig {
                headless: true,
                content: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")),
                seed: Some(1),
                ..AppConfig::default()
            });
            app.insert_resource(ActiveRenderer(Box::new(recording)))
                .insert_resource(Log(log.clone()))
                .init_resource::<Watch>()
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    50,
                )))
                .add_systems(Last, frame_ends);
            let guild = start_a_run(&mut app);
            until(&mut app, "the run's end", |app| {
                run_state(app) == Some(RunState::Summary)
            });
            assert_eq!(
                app.world().resource::<Nameplates>().guild(),
                Some(guild.as_str())
            );

            let watch = app.world().resource::<Watch>();
            eprintln!(
                "{} frames checked, {} plates, at most {}, {} guild lines, heroes {:?}, pool {:?}",
                watch.frames_checked,
                watch.plates_seen,
                watch.most,
                watch.guild_lines,
                watch.hero_names,
                watch.pools
            );
            assert!(
                watch.problems.is_empty(),
                "{} problems, first {:?}",
                watch.problems.len(),
                watch.problems.first()
            );
            assert_eq!(
                watch.pools,
                vec![NAMEPLATE_POOL],
                "the pool never changes size"
            );
            assert!(watch.frames_checked > 100, "{}", watch.frames_checked);
            assert!(watch.most > 5, "a fight names its enemies too");
            assert!(watch.guild_lines > 0, "the guild hero has a guild line");
            assert!(watch.hero_names.iter().any(|name| name == "Namer"));
            assert_eq!(watch.hero_names.len(), 5, "{:?}", watch.hero_names);
        }
        /// The frame counter the posing system last wrote, and the models it posed with it.
        #[derive(Resource, Default)]
        struct Frames {
            count: f32,
            posed: Vec<ModelHandle>,
            checked: u64,
            problems: Vec<String>,
        }

        /// An `Update` system that moves every plate's model to `x` = the frame's counter. Ordered after the
        /// list only so that `play_scene`'s own `set_pose`s cannot land after it and so that it sees this
        /// frame's plates; nothing orders it against the head read, which must still see its pose.
        fn pose_every_plate(
            mut renderer: ResMut<ActiveRenderer>,
            plates: Res<Nameplates>,
            mut frames: ResMut<Frames>,
        ) {
            frames.count += 1.0;
            let x = frames.count;
            frames.posed.clear();
            for plate in plates.plates() {
                renderer.0.set_pose(
                    plate.model,
                    Pose {
                        pos: [x, 0.0, 0.0],
                        yaw: 0.0,
                    },
                    0.0,
                );
                frames.posed.push(plate.model);
            }
        }

        fn heads_seen(plates: Res<Nameplates>, mut frames: ResMut<Frames>) {
            let mut problems = Vec::new();
            let mut checked = false;
            for plate in plates.plates() {
                if !frames.posed.contains(&plate.model) {
                    continue;
                }
                checked = true;
                match plate.point {
                    Some(point) if point[0] == frames.count => {}
                    other => problems.push(format!(
                        "frame {}: {:?} read at {other:?}",
                        frames.count, plate.name
                    )),
                }
            }
            frames.checked += u64::from(checked);
            frames.problems.extend(problems);
        }

        // [PRES-127] [PRES-100] Issue #34 rev 2: a head is read after every `Update` system, so a pose set in
        // `Update` is the one each name is placed at that same frame. Read in `Update`, the head raced
        // wenilla's socket copy, and names over running units jittered.
        #[test]
        fn heads_are_read_after_every_update_system() {
            let mut app = build(AppConfig {
                headless: true,
                content: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")),
                seed: Some(1),
                ..AppConfig::default()
            });
            app.insert_resource(ActiveRenderer(Box::new(RecordingRenderer::new())))
                .init_resource::<Frames>()
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    50,
                )))
                .add_systems(
                    Update,
                    pose_every_plate
                        .after(list_nameplates)
                        .run_if(in_state(AppState::Run)),
                )
                .add_systems(Last, heads_seen.run_if(in_state(AppState::Run)));
            start_a_run(&mut app);
            until(&mut app, "200 frames with names", |app| {
                app.world().resource::<Frames>().checked >= 200
                    || run_state(app) == Some(RunState::Summary)
            });
            let frames = app.world().resource::<Frames>();
            assert!(
                frames.problems.is_empty(),
                "{} problems, first {:?}",
                frames.problems.len(),
                frames.problems.first()
            );
            assert!(
                frames.checked >= 100,
                "{} frames with names",
                frames.checked
            );
        }

        /// What a renderer that draws names was told, replayed from its `SetName` calls.
        #[derive(Resource, Default)]
        struct Handed {
            log_read: usize,
            /// Each model's last `SetName`.
            last: BTreeMap<ModelHandle, Option<UnitName>>,
            frames_checked: u64,
            names_seen: u64,
            guild_lines: u64,
            problems: Vec<String>,
        }

        impl Handed {
            /// The names on the renderer now.
            fn shown(&self) -> BTreeMap<ModelHandle, UnitName> {
                self.last
                    .iter()
                    .filter_map(|(model, name)| Some((*model, name.clone()?)))
                    .collect()
            }
        }

        /// The names the overlay would draw this frame, written out from the plates as the overlay draws
        /// them, not through `Nameplates::wanted`.
        fn overlay_names(plates: &Nameplates, unit_names: bool) -> BTreeMap<ModelHandle, UnitName> {
            if !unit_names {
                return BTreeMap::new();
            }
            plates
                .plates()
                .iter()
                .map(|plate| {
                    let mut lines = vec![plate.name.clone()];
                    if let Some(guild) = &plate.guild {
                        lines.push(format!("<{guild}>"));
                    }
                    let tone = match plate.side {
                        Side::Hero => NameTone::Party,
                        Side::Enemy => NameTone::Hostile,
                    };
                    (plate.model, UnitName { lines, tone })
                })
                .collect()
        }

        /// At the frame's end: this frame's `SetName`s replayed, then, in a run, what the renderer shows
        /// against what the overlay would, and every overlay node hidden.
        fn names_handed(
            log: Res<Log>,
            state: Option<Res<State<AppState>>>,
            plates: Res<Nameplates>,
            prefs: Res<Prefs>,
            nodes: Query<&Visibility, With<NameplateText>>,
            mut handed: ResMut<Handed>,
        ) {
            let calls = log.0.calls_since(handed.log_read);
            handed.log_read += calls.len();
            let mut problems = Vec::new();
            for call in calls {
                if let RenderCall::SetName { model, name } = call {
                    if handed.last.get(&model) == Some(&name) {
                        problems.push(format!("{model:?} handed {name:?} twice in a row"));
                    }
                    handed.last.insert(model, name);
                }
            }
            if state.is_some_and(|state| *state.get() == AppState::Run) {
                let shown = handed.shown();
                let wanted = overlay_names(&plates, prefs.unit_names);
                if shown != wanted {
                    problems.push(format!(
                        "the renderer shows {shown:?}, the overlay {wanted:?}"
                    ));
                }
                if nodes.iter().any(|shown| *shown != Visibility::Hidden) {
                    problems.push("an overlay node is shown".to_owned());
                }
                handed.frames_checked += 1;
                handed.names_seen += shown.len() as u64;
                handed.guild_lines +=
                    shown.values().filter(|name| name.lines.len() == 2).count() as u64;
            }
            handed.problems.extend(problems);
        }

        fn drawing_names_app() -> App {
            let recording = RecordingRenderer::drawing_names();
            let log = recording.log();
            let mut app = build(AppConfig {
                headless: true,
                content: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")),
                seed: Some(1),
                ..AppConfig::default()
            });
            app.insert_resource(ActiveRenderer(Box::new(recording)))
                .insert_resource(Log(log))
                .init_resource::<Handed>()
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    50,
                )))
                .add_systems(Last, names_handed);
            app
        }

        fn assert_no_problems(handed: &Handed) {
            assert!(
                handed.problems.is_empty(),
                "{} problems, first {:?}",
                handed.problems.len(),
                handed.problems.first()
            );
        }

        // [PRES-127] [PRES-100] A whole run on a renderer that draws names: after every frame the names its
        // `SetName` calls leave on it are exactly the names the overlay would draw (same models, lines and
        // tone by side), no call repeats a model's last name, and every overlay node stays hidden.
        #[test]
        fn a_renderer_that_draws_names_gets_exactly_the_shown_names() {
            let mut app = drawing_names_app();
            start_a_run(&mut app);
            until(&mut app, "the run's end", |app| {
                run_state(app) == Some(RunState::Summary)
            });
            let handed = app.world().resource::<Handed>();
            eprintln!(
                "{} frames checked, {} names, {} guild lines",
                handed.frames_checked, handed.names_seen, handed.guild_lines
            );
            assert_no_problems(handed);
            assert!(handed.frames_checked > 100, "{}", handed.frames_checked);
            assert!(handed.names_seen > 0, "names were handed over");
            assert!(
                handed.guild_lines > 0,
                "the guild hero's line was handed over"
            );
        }

        // [PRES-127] With Unit names off every name comes off the renderer by the next frame; back on, they
        // come back.
        #[test]
        fn unit_names_off_takes_every_name_off_the_renderer() {
            let mut app = drawing_names_app();
            start_a_run(&mut app);
            until(&mut app, "names on the renderer", |app| {
                !app.world().resource::<Handed>().shown().is_empty()
            });
            app.world_mut().resource_mut::<Prefs>().unit_names = false;
            app.update();
            {
                let handed = app.world().resource::<Handed>();
                assert!(!handed.last.is_empty());
                assert!(
                    handed.shown().is_empty(),
                    "still shown: {:?}",
                    handed.shown()
                );
            }
            for _ in 0..20 {
                app.update();
            }
            assert!(app.world().resource::<Handed>().shown().is_empty());
            app.world_mut().resource_mut::<Prefs>().unit_names = true;
            app.update();
            let handed = app.world().resource::<Handed>();
            let plates = app.world().resource::<Nameplates>();
            assert_eq!(handed.shown(), overlay_names(plates, true));
            assert!(!handed.shown().is_empty(), "the names are back");
            assert_no_problems(handed);
        }
    }
}
