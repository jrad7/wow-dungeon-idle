//! Floating combat text (spec 10 §3.6, `[PRES-041]`, `[PRES-100]`): a number over a unit's head for each
//! `Damage` and `Heal`, which drifts up and fades.
//!
//! [`Floating`] is the model, with no drawing: a fixed pool of [`FLOAT_POOL`] slots, each holding one
//! event's text or nothing. A text shows its own event's `amount`, never a sum: `absorbed` and `overheal`
//! go beside it in words, a crit is larger, and the colour is the school's.
//!
//! **When the head is read.** A text takes its point from the target's `Head` socket once, on the frame
//! after its event, before that frame's events reach the scene ([`anchor_floating`] runs ahead of
//! `scene::play_scene`). The port's `anchor` answers as of the last frame on wenilla and the pose being
//! tweened to on the stub (spec 10's change log, 3.2.7), so a read in the same frame as a `set_pose` would
//! disagree between them. A text whose target is still being staged under the swirl waits; one whose target
//! is out of view is dropped. Its life counts from the read, in game time.
//!
//! The drawing is a pool of [`FloatingText`] nodes, made with the run and reused (`[PRES-100]`): a node's
//! words are rewritten only when its slot takes a new text, into the buffer it already has.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use bevy::prelude::*;
use idle_content::common::School;
use idle_render::{Renderer, Socket};
use idle_sim::EventKind;

use crate::player::Dispatch;
use crate::player::pacing::factor;
use crate::render::ActiveRenderer;
use crate::scene::CurrentFight;
use crate::scene::combat::FightScene;
use crate::session::Session;
use crate::states::AppState;
use crate::ui::{FloatingText, FloatingWords, UiFonts, floating_text, theme};

/// Texts on screen at once. A busy fight's newest takes the oldest's slot.
pub const FLOAT_POOL: usize = 24;
/// A text's life, in game time.
pub const FLOAT_SECS: f32 = 1.4;
/// The share of its life after which a text fades.
const FADE_FROM: f32 = 0.55;
/// The stagger's places, by turns: the middle, the right, the left.
const LANES: u8 = 3;

/// What a text says beside its amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatKind {
    Damage { absorbed: u32 },
    Heal { overheal: u32 },
}

/// One event's text.
#[derive(Clone, Debug, PartialEq)]
pub struct FloatText {
    pub unit: u32,
    /// The event's own `amount`, as it came.
    pub amount: u32,
    pub kind: FloatKind,
    pub school: School,
    pub crit: bool,
    /// Where along the stagger it starts.
    pub lane: u8,
    /// The target's `Head`, in the port's yards, once read.
    pub point: Option<[f32; 3]>,
    /// Game time since the point was read.
    pub age: f32,
    /// Which text this is, in the order they came, so a node knows when its slot has a new one.
    pub serial: u64,
}

impl FloatText {
    /// The words, written into `out`, which keeps its buffer.
    pub fn words(&self, out: &mut String) {
        out.clear();
        // Writing to a `String` cannot fail.
        let _ = match self.kind {
            FloatKind::Damage { absorbed } if absorbed > 0 && self.amount == 0 => {
                write!(out, "({absorbed} absorbed)")
            }
            FloatKind::Damage { absorbed } if absorbed > 0 => {
                write!(out, "{} ({absorbed} absorbed)", self.amount)
            }
            FloatKind::Damage { .. } => write!(out, "{}", self.amount),
            FloatKind::Heal { overheal } if overheal > 0 => {
                write!(out, "+{} ({overheal} overheal)", self.amount)
            }
            FloatKind::Heal { .. } => write!(out, "+{}", self.amount),
        };
    }

    /// The words, as a new string, for a test or a tooltip.
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.words(&mut out);
        out
    }

    /// How far up it has drifted, from 0 to 1.
    pub fn rise(&self) -> f32 {
        (self.age / FLOAT_SECS).clamp(0.0, 1.0)
    }

    /// How opaque it is: whole until [`FADE_FROM`], then to nothing.
    pub fn alpha(&self) -> f32 {
        let fade = (self.rise() - FADE_FROM) / (1.0 - FADE_FROM);
        1.0 - fade.clamp(0.0, 1.0)
    }

    pub const fn text_size(&self) -> f32 {
        if self.crit {
            theme::FONT_FLOAT_CRIT
        } else {
            theme::FONT_FLOAT
        }
    }

    /// Pixels to the side of the head it starts at.
    pub fn stagger(&self) -> f32 {
        match self.lane % LANES {
            0 => 0.0,
            1 => theme::FLOAT_STAGGER,
            _ => -theme::FLOAT_STAGGER,
        }
    }
}

/// The pool of texts.
#[derive(Resource, Debug)]
pub struct Floating {
    slots: Vec<Option<FloatText>>,
    serial: u64,
    /// The next lane per unit, for this fight.
    lanes: BTreeMap<u32, u8>,
}

impl Default for Floating {
    fn default() -> Self {
        Self {
            slots: vec![None; FLOAT_POOL],
            serial: 0,
            lanes: BTreeMap::new(),
        }
    }
}

impl Floating {
    /// Every slot, in order, empty or not. Always [`FLOAT_POOL`] long.
    pub fn slots(&self) -> &[Option<FloatText>] {
        &self.slots
    }

    /// The texts there are.
    pub fn texts(&self) -> impl Iterator<Item = &FloatText> {
        self.slots.iter().flatten()
    }

    /// An event dispatch let out. `cut` is catch-up's last stage or a skip, which shows no text: a skip
    /// would otherwise put a whole fight's worth up in one frame.
    pub fn on_event(&mut self, kind: &EventKind, cut: bool) {
        let (unit, amount, kind, school, crit) = match kind {
            // Unit ids start again with each fight.
            EventKind::CombatStarted { .. } => {
                self.clear();
                return;
            }
            EventKind::Damage {
                target,
                amount,
                school,
                crit,
                absorbed,
                ..
            } => (
                target.0,
                *amount,
                FloatKind::Damage {
                    absorbed: *absorbed,
                },
                *school,
                *crit,
            ),
            EventKind::Heal {
                target,
                amount,
                school,
                crit,
                overheal,
                ..
            } => (
                target.0,
                *amount,
                FloatKind::Heal {
                    overheal: *overheal,
                },
                *school,
                *crit,
            ),
            _ => return,
        };
        if cut {
            return;
        }
        let lane = self.lanes.entry(unit).or_insert(0);
        let this_lane = *lane;
        *lane = (*lane + 1) % LANES;
        self.serial += 1;
        let text = FloatText {
            unit,
            amount,
            kind,
            school,
            crit,
            lane: this_lane,
            point: None,
            age: 0.0,
            serial: self.serial,
        };
        // An empty slot, or else the oldest text's.
        let at = self
            .slots
            .iter()
            .position(Option::is_none)
            .or_else(|| {
                (0..self.slots.len())
                    .min_by_key(|&i| self.slots[i].as_ref().map_or(0, |t| t.serial))
            })
            .unwrap_or(0);
        if let Some(slot) = self.slots.get_mut(at) {
            *slot = Some(text);
        }
    }

    /// Reads the head of each text that has none yet. Before the frame's events reach the scene, so every
    /// answer is as of the last frame.
    pub fn anchor(&mut self, fight: &FightScene, renderer: &dyn Renderer) {
        if fight.staging() {
            return;
        }
        for slot in &mut self.slots {
            let Some(text) = slot else {
                continue;
            };
            if text.point.is_some() {
                continue;
            }
            match fight.model_of(text.unit) {
                Some(model) => text.point = Some(renderer.anchor(model, Socket::Head)),
                None => *slot = None,
            }
        }
    }

    /// A frame's game time: each text with a point ages, and one past its life goes.
    pub fn advance(&mut self, dt_secs: f32) {
        let dt = if dt_secs.is_finite() {
            dt_secs.max(0.0)
        } else {
            0.0
        };
        for slot in &mut self.slots {
            if let Some(text) = slot
                && text.point.is_some()
            {
                text.age += dt;
                if text.age >= FLOAT_SECS {
                    *slot = None;
                }
            }
        }
    }

    pub fn clear(&mut self) {
        self.slots.fill(None);
        self.lanes.clear();
    }
}

/// The pool's nodes, with the run.
pub(crate) fn spawn_floating(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    mut floating: ResMut<Floating>,
) {
    floating.clear();
    for slot in 0..FLOAT_POOL {
        commands.spawn((DespawnOnExit(AppState::Run), floating_text(&fonts, slot)));
    }
}

/// Heads for the texts of the frame before. Ahead of `scene::play_scene`.
pub(crate) fn anchor_floating(
    fight: Res<CurrentFight>,
    renderer: Res<ActiveRenderer>,
    mut floating: ResMut<Floating>,
) {
    floating.anchor(&fight.0, renderer.0.as_ref());
}

/// What dispatch let out this frame, then the frame's game time. After `scene::play_scene`.
pub(crate) fn take_floating(
    time: Res<Time<Real>>,
    session: Res<Session>,
    dispatch: Res<Dispatch>,
    mut floating: ResMut<Floating>,
) {
    let cut = dispatch.cut_animations;
    for event in dispatch.released() {
        floating.on_event(&event.kind, cut);
    }
    floating.advance(time.delta_secs() * factor(session.speed()) as f32);
}

/// Each node over its text's head, through the engine's camera. With no window there is no viewport, so
/// every node stays hidden, as the stub's nameplates do.
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn draw_floating(
    floating: Res<Floating>,
    renderer: Res<ActiveRenderer>,
    ui_scale: Res<UiScale>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut nodes: Query<(&mut FloatingText, &mut Node, &mut Visibility, &Children)>,
    mut texts: Query<(&mut Text, &mut TextColor, &mut TextFont), With<FloatingWords>>,
) {
    let camera = cameras.iter().find(|(camera, _)| camera.is_active);
    for (mut node, mut layout, mut shown, children) in &mut nodes {
        let Some(mut parts) = children
            .first()
            .and_then(|child| texts.get_mut(*child).ok())
        else {
            continue;
        };
        let (words, colour, font) = (&mut parts.0, &mut parts.1, &mut parts.2);
        let text = floating.slots().get(node.slot).and_then(Option::as_ref);
        let at = text.and_then(|text| {
            let point = Vec3::from_array(renderer.0.scene_point(text.point?));
            let (camera, transform) = camera?;
            camera.world_to_viewport(transform, point).ok()
        });
        let (Some(text), Some(at)) = (text, at) else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        if node.serial != text.serial {
            node.serial = text.serial;
            text.words(&mut words.0);
            theme::resize(font, text.text_size());
        }
        let scale = ui_scale.0.max(f32::EPSILON);
        let left = px(at.x / scale - theme::FLOAT_WIDTH / 2.0 + text.stagger());
        let top = px(at.y / scale - text.text_size() - text.rise() * theme::FLOAT_RISE);
        if layout.left != left {
            layout.left = left;
        }
        if layout.top != top {
            layout.top = top;
        }
        colour.set_if_neq(TextColor(
            theme::school_colour(text.school).with_alpha(text.alpha()),
        ));
        shown.set_if_neq(Visibility::Inherited);
    }
}

/// `AppState::Run` ended.
pub(crate) fn forget_floating(mut floating: ResMut<Floating>) {
    floating.clear();
}

#[cfg(test)]
mod tests {
    use idle_sim::state::UnitId;

    use super::*;

    fn damage(target: u32, amount: u32, crit: bool, absorbed: u32) -> EventKind {
        EventKind::Damage {
            source: UnitId(9),
            target: UnitId(target),
            amount,
            school: School::Fire,
            crit,
            absorbed,
            overkill: 0,
            hp: 1,
        }
    }

    fn heal(target: u32, amount: u32, overheal: u32) -> EventKind {
        EventKind::Heal {
            source: UnitId(9),
            target: UnitId(target),
            amount,
            school: School::Holy,
            crit: false,
            overheal,
            hp: 1,
        }
    }

    fn only(floating: &Floating) -> &FloatText {
        let mut texts = floating.texts();
        let text = texts.next().expect("a text");
        assert!(texts.next().is_none(), "one text");
        text
    }

    // [PRES-041] Each text is its own event's amount, with absorbed and overheal beside it in words, never
    // added in or taken out.
    #[test]
    fn a_text_says_its_events_own_amount() {
        for (event, words, crit) in [
            (damage(1, 123, false, 0), "123", false),
            (damage(1, 80, true, 40), "80 (40 absorbed)", true),
            (damage(1, 0, false, 55), "(55 absorbed)", false),
            (heal(1, 300, 0), "+300", false),
            (heal(1, 300, 120), "+300 (120 overheal)", false),
        ] {
            let mut floating = Floating::default();
            floating.on_event(&event, false);
            let text = only(&floating);
            assert_eq!(text.text(), words, "{event:?}");
            assert_eq!(text.crit, crit);
            let size = if crit {
                theme::FONT_FLOAT_CRIT
            } else {
                theme::FONT_FLOAT
            };
            assert!((text.text_size() - size).abs() < f32::EPSILON);
        }
        let mut floating = Floating::default();
        floating.on_event(&damage(1, 5, false, 0), false);
        assert_eq!(only(&floating).school, School::Fire, "the school's colour");
    }

    // Spec 10 §3.4: a skip or catch-up's last stage shows no text, and a new fight forgets the last one's.
    #[test]
    fn a_cut_shows_nothing_and_a_fight_starts_clear() {
        let mut floating = Floating::default();
        floating.on_event(&damage(1, 5, false, 0), true);
        assert_eq!(floating.texts().count(), 0);
        floating.on_event(&damage(1, 5, false, 0), false);
        floating.on_event(
            &EventKind::CombatStarted {
                prepare: false,
                pack: "pack:x".to_owned(),
                units: Vec::new(),
            },
            false,
        );
        assert_eq!(floating.texts().count(), 0);
    }

    // [PRES-100] The pool never grows: past its size the oldest text gives up its slot.
    #[test]
    fn the_pool_stays_its_size() {
        let mut floating = Floating::default();
        for amount in 0..(FLOAT_POOL as u32 * 3) {
            floating.on_event(&damage(amount % 4, amount + 1, false, 0), false);
            assert_eq!(floating.slots().len(), FLOAT_POOL);
        }
        let mut amounts: Vec<u32> = floating.texts().map(|text| text.amount).collect();
        amounts.sort_unstable();
        let newest: Vec<u32> = (FLOAT_POOL as u32 * 2 + 1..=FLOAT_POOL as u32 * 3).collect();
        assert_eq!(amounts, newest, "the newest stay");
    }

    // A text ages only once it has a point, fades over the end of its life, and goes.
    #[test]
    fn a_text_rises_fades_and_goes() {
        let mut floating = Floating::default();
        floating.on_event(&damage(1, 5, false, 0), false);
        floating.advance(1.0);
        assert!(only(&floating).age.abs() < f32::EPSILON, "no point, no age");
        floating.slots[0].as_mut().expect("the text").point = Some([0.0; 3]);
        floating.advance(FLOAT_SECS * 0.5);
        let text = only(&floating);
        assert!((text.rise() - 0.5).abs() < 1e-4);
        assert!((text.alpha() - 1.0).abs() < f32::EPSILON);
        floating.advance(FLOAT_SECS * 0.3);
        let alpha = only(&floating).alpha();
        assert!(alpha > 0.0 && alpha < 1.0, "{alpha}");
        floating.advance(FLOAT_SECS * 0.2);
        assert_eq!(floating.texts().count(), 0);
    }

    // Texts on one unit take the lanes by turns, so a quick pair does not overlap.
    #[test]
    fn texts_on_one_unit_stagger() {
        let mut floating = Floating::default();
        for _ in 0..4 {
            floating.on_event(&damage(1, 5, false, 0), false);
        }
        floating.on_event(&damage(2, 5, false, 0), false);
        let lanes: Vec<(u32, u8)> = floating.texts().map(|t| (t.unit, t.lane)).collect();
        assert_eq!(lanes, vec![(1, 0), (1, 1), (1, 2), (1, 0), (2, 0)]);
        let staggers: Vec<f32> = floating.texts().map(FloatText::stagger).collect();
        assert!(staggers[1] > 0.0 && staggers[2] < 0.0 && staggers[0].abs() < f32::EPSILON);
    }

    /// A whole run in the real app, watched frame by frame.
    mod in_the_app {
        use std::path::Path;
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;
        use idle_render::{RecordingRenderer, RenderCall, RenderLog};
        use idle_sim::Command;
        use idle_sim::state::Speed;

        use super::super::*;
        use crate::screens::Intent;
        use crate::states::RunState;
        use crate::{AppConfig, build};

        /// What the watch saw, over the run.
        #[derive(Resource, Default)]
        struct Watch {
            /// The newest serial and the log's length when the frame began.
            serial_at_start: u64,
            log_at_start: usize,
            /// The log's length when `Update` was done, before unit names read their heads in `PostUpdate`
            /// (issue #34 rev 2): those come after the frame's moves on purpose.
            log_at_update_end: usize,
            texts: u64,
            /// Damage and Heal let out with no cut, and with one.
            shown_for: u64,
            cut: u64,
            anchored: u64,
            pools: Vec<usize>,
            frames_in_run: u64,
            problems: Vec<String>,
        }

        #[derive(Resource)]
        struct Log(RenderLog);

        fn newest(floating: &Floating) -> u64 {
            floating.texts().map(|text| text.serial).max().unwrap_or(0)
        }

        fn frame_starts(floating: Res<Floating>, log: Res<Log>, mut watch: ResMut<Watch>) {
            watch.serial_at_start = watch.serial_at_start.max(newest(&floating));
            watch.log_at_start = log.0.len();
        }

        fn update_ends(log: Res<Log>, mut watch: ResMut<Watch>) {
            watch.log_at_update_end = log.0.len();
        }

        /// Right after the frame's texts are made: each new one is one released event, in order, with its
        /// own numbers, and none has a head yet.
        fn texts_made(dispatch: Res<Dispatch>, floating: Res<Floating>, mut watch: ResMut<Watch>) {
            let wanted: Vec<(u32, u32, FloatKind, bool)> = dispatch
                .released()
                .iter()
                .filter_map(|event| match &event.kind {
                    EventKind::Damage {
                        target,
                        amount,
                        absorbed,
                        crit,
                        ..
                    } => Some((
                        target.0,
                        *amount,
                        FloatKind::Damage {
                            absorbed: *absorbed,
                        },
                        *crit,
                    )),
                    EventKind::Heal {
                        target,
                        amount,
                        overheal,
                        crit,
                        ..
                    } => Some((
                        target.0,
                        *amount,
                        FloatKind::Heal {
                            overheal: *overheal,
                        },
                        *crit,
                    )),
                    _ => None,
                })
                .collect();
            let from = watch.serial_at_start;
            let mut made: Vec<&FloatText> =
                floating.texts().filter(|text| text.serial > from).collect();
            made.sort_by_key(|text| text.serial);
            let made_keys: Vec<(u32, u32, FloatKind, bool)> = made
                .iter()
                .map(|text| (text.unit, text.amount, text.kind, text.crit))
                .collect();
            if dispatch.cut_animations {
                watch.cut += wanted.len() as u64;
                if !made.is_empty() {
                    watch
                        .problems
                        .push(format!("{} texts in a cut", made.len()));
                }
            } else {
                watch.shown_for += wanted.len() as u64;
                // A frame with more than the pool holds keeps its newest.
                let tail = wanted.len().saturating_sub(FLOAT_POOL);
                if made_keys != wanted[tail..] {
                    watch
                        .problems
                        .push(format!("made {made_keys:?} for {:?}", &wanted[tail..]));
                }
            }
            if made.iter().any(|text| text.point.is_some()) {
                watch
                    .problems
                    .push("a head read in its event's frame".to_owned());
            }
            watch.texts += made.len() as u64;
            watch.serial_at_start = watch.serial_at_start.max(newest(&floating));
        }

        /// At the frame's end: no head was read in `Update` after anything moved in it, and the pool is its
        /// size.
        fn frame_ends(
            log: Res<Log>,
            state: Option<Res<State<AppState>>>,
            nodes: Query<&FloatingText>,
            mut watch: ResMut<Watch>,
        ) {
            let frame = log.0.calls_since(watch.log_at_start);
            let in_update = watch
                .log_at_update_end
                .saturating_sub(watch.log_at_start)
                .min(frame.len());
            let mut moved = false;
            for call in &frame[..in_update] {
                match call {
                    RenderCall::SetPose { .. } => moved = true,
                    RenderCall::Anchor { .. } if moved => {
                        watch
                            .problems
                            .push("a head read after a set_pose".to_owned());
                    }
                    RenderCall::Anchor { .. } => watch.anchored += 1,
                    _ => {}
                }
            }
            if state.is_some_and(|state| *state.get() == AppState::Run) {
                watch.frames_in_run += 1;
                let pool = nodes.iter().count();
                if watch.pools.last() != Some(&pool) {
                    watch.pools.push(pool);
                }
            }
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

        // [PRES-041] [PRES-100] A whole Ragefire Chasm run at 2×, the frame watched each time: every text is
        // one `Damage` or `Heal`, with that event's own amount, absorbed, overheal and crit, made the frame it
        // was let out; its head is read on a later frame and never after a `set_pose` in the same frame
        // (spec 10's change log, 3.2.7); and the pool of nodes is the same size from the run's start to its
        // end. A skip or catch-up's last stage makes none.
        #[test]
        fn a_whole_run_shows_each_events_own_text_from_a_flat_pool() {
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
                .add_systems(First, frame_starts)
                .add_systems(
                    Update,
                    texts_made.after(take_floating).before(draw_floating),
                )
                .add_systems(
                    PostUpdate,
                    update_ends.before(crate::hud::nameplates::anchor_nameplates),
                )
                .add_systems(Last, frame_ends);
            app.finish();
            app.cleanup();

            until(&mut app, "the main menu", |app| {
                app_state(app) == AppState::MainMenu
            });
            app.world_mut().write_message(Intent::NewGame);
            app.update();
            app.update();
            until(&mut app, "hero creation", |app| {
                app_state(app) == AppState::HeroCreation
            });
            issue(
                &mut app,
                command(
                    r#"{ "CreateHero": {
                        "name": "Floater", "race": "race:undead", "class": "class:priest",
                        "spec": "spec:priest.holy",
                        "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
                    } }"#,
                ),
            );
            issue(&mut app, Command::SetAutoPick { enabled: true });
            let starter = app
                .world()
                .resource::<Session>()
                .pending_choice()
                .expect("the starter trait")
                .id;
            issue(
                &mut app,
                Command::ResolveChoice {
                    choice: starter,
                    option: 0,
                    payload: None,
                },
            );
            until(&mut app, "the hub", |app| app_state(app) == AppState::Hub);
            issue(&mut app, Command::SetSpeed { speed: Speed::X2 });
            issue(
                &mut app,
                command(
                    r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
                ),
            );
            until(&mut app, "the run's end", |app| {
                run_state(app) == Some(RunState::Summary)
            });

            let watch = app.world().resource::<Watch>();
            let cutins = log
                .calls()
                .iter()
                .filter(|call| {
                    matches!(call, RenderCall::SetCamera { blend_secs, .. }
                        if (*blend_secs - 0.15).abs() < 1e-6)
                })
                .count();
            eprintln!(
                "{} frames in the run, {} texts for {} events shown and {} cut, {} heads read, {cutins} cut-ins, pool {:?}",
                watch.frames_in_run,
                watch.texts,
                watch.shown_for,
                watch.cut,
                watch.anchored,
                watch.pools
            );
            assert!(
                watch.problems.is_empty(),
                "{} problems, first {:?}",
                watch.problems.len(),
                watch.problems.first()
            );
            assert_eq!(watch.pools, vec![FLOAT_POOL], "the pool never changes size");
            // 439 on task 5.2.3's kits (fewer, bigger hits per run); 500+ before.
            assert!(watch.texts > 400, "{} texts", watch.texts);
            assert!(watch.anchored > 0, "heads were read");
            assert!(cutins > 0, "a run at 2× has a cut-in");
        }
    }
}
