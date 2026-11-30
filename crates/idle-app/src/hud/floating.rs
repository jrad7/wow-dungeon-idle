//! Floating combat text (spec 10 §3.6, `[PRES-041]`, `[PRES-100]`): a number over a unit's head for each
//! `Damage` and `Heal`, which drifts up and fades.
//!
//! [`Floating`] is the model, with no drawing: a fixed pool of [`FLOAT_POOL`] slots, each holding one
//! event's text or nothing. A text shows its own event's `amount`, never a sum.
//!
//! **Two rule sets** ([`FloatRules`]), picked in one place, [`take_floating`], by the theme
//! ([`float_rules`], issue #36):
//! - **Game rules**, in the Flat theme or on a renderer that does not draw combat text (the stub):
//!   `absorbed` and `overheal` go beside the amount in words, a crit is larger, and the colour is the
//!   school's. The app draws them.
//! - **Client rules**, in the Native theme on a renderer that draws combat text
//!   ([`idle_render::ModelRenderer::draws_combat_text`]): the 1.12 client's look (issue #35). A bare number, `Absorb` for a whole absorb, `+N` for a heal; white
//!   for a hero's basic attack, the client's gold for the rest, red for damage on a hero, green for a
//!   heal; a crit by its style, not its colour. Each text is handed to the renderer once, with
//!   `float_text`, where the head would be read, and leaves the pool; the renderer draws it and the app
//!   draws no node.
//!
//! **When the head is read.** A text takes its point from the target's `Head` socket once, on the frame
//! after its event, before that frame's events reach the scene ([`anchor_floating`] runs ahead of
//! `scene::play_scene`). The port's `anchor` answers as of the last frame on wenilla and the pose being
//! tweened to on the stub (spec 10's change log, 3.2.7), so a read in the same frame as a `set_pose` would
//! disagree between them. A text whose target is still being staged under the swirl waits; one whose target
//! is out of view is dropped. Its life counts from the read, in game time. A client-rules text is handed
//! over at that same moment, with the same waits.
//!
//! The drawing is a pool of [`FloatingText`] nodes, made with the run and reused (`[PRES-100]`): a node's
//! words are rewritten only when its slot takes a new text, into the buffer it already has.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::common::School;
use idle_render::{FloatStyle, Renderer, Socket};
use idle_sim::state::{Team, Tick};
use idle_sim::{Event, EventKind};

use crate::player::Dispatch;
use crate::player::pacing::factor;
use crate::render::ActiveRenderer;
use crate::scene::CurrentFight;
use crate::scene::combat::{FightScene, is_basic_attack};
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{ActiveTheme, FloatingText, FloatingWords, Theme, UiFonts, floating_text, theme};

/// Texts on screen at once. A busy fight's newest takes the oldest's slot.
pub const FLOAT_POOL: usize = 24;
/// A text's life, in game time.
pub const FLOAT_SECS: f32 = 1.4;
/// The share of its life after which a text fades.
const FADE_FROM: f32 = 0.55;
/// The stagger's places, by turns: the middle, the right, the left.
const LANES: u8 = 3;

/// The client's white: a melee swing or a basic shot (`benilla-app` `combat_text/law.rs`).
pub const CLIENT_WHITE: [u8; 3] = [255, 255, 255];
/// The client's spell gold, `0xFFFFDE00` (`benilla-app` `combat_text/law.rs` `COLOR_SPELL_GOLD`).
pub const CLIENT_GOLD: [u8; 3] = [255, 222, 0];
/// The client's damage-taken red, `{r = 1, g = 0.1, b = 0.1}` rounded as `law.rs` `argb` rounds
/// (`Blizzard_CombatText.lua` `COMBAT_TEXT_TYPE_INFO["DAMAGE"]`, line 30; the owner's approval note).
pub const CLIENT_RED: [u8; 3] = [255, 26, 26];
/// The client's heal green, `{r = 0.1, g = 1, b = 0.1}` (`Blizzard_CombatText.lua`
/// `COMBAT_TEXT_TYPE_INFO["HEAL"]` / `["HEAL_CRIT"]`, lines 68-69; owner's D4 (a)).
pub const CLIENT_HEAL: [u8; 3] = [26, 255, 26];
/// The word for a whole absorb (enUS `GlobalStrings.lua` `ABSORB`).
pub const ABSORB_WORD: &str = "Absorb";

/// Which rules decide a text's words, colour and size (`[PRES-041]`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FloatRules {
    /// The game's own: amounts with `absorbed` and `overheal` in words, school colours, drawn by the app.
    #[default]
    Game,
    /// The 1.12 client's look, handed to a renderer that draws combat text.
    Client,
}

/// A client-rules colour, by what it means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientColour {
    /// A hero's basic attack on an enemy.
    White,
    /// Any other damage on an enemy.
    Gold,
    /// Damage on a hero.
    Red,
    /// A heal.
    Heal,
}

impl ClientColour {
    pub const fn rgb(self) -> [u8; 3] {
        match self {
            Self::White => CLIENT_WHITE,
            Self::Gold => CLIENT_GOLD,
            Self::Red => CLIENT_RED,
            Self::Heal => CLIENT_HEAL,
        }
    }
}

/// What a text says beside its amount, or under the client rules, how it looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatKind {
    Damage {
        absorbed: u32,
    },
    Heal {
        overheal: u32,
    },
    /// Client rules: `Word` says `Absorb`; a number is bare, or `+N` for a heal.
    Client {
        style: FloatStyle,
        colour: ClientColour,
    },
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
            FloatKind::Client {
                style: FloatStyle::Word,
                ..
            } => write!(out, "{ABSORB_WORD}"),
            FloatKind::Client {
                colour: ClientColour::Heal,
                ..
            } => write!(out, "+{}", self.amount),
            FloatKind::Client { .. } => write!(out, "{}", self.amount),
        };
    }

    /// A client-rules text as the port carries it (`[PRES-041]`); `None` for a game-rules text.
    pub fn port_text(&self) -> Option<idle_render::FloatText> {
        let FloatKind::Client { style, colour } = self.kind else {
            return None;
        };
        Some(idle_render::FloatText {
            words: self.text(),
            style,
            rgb: colour.rgb(),
        })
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
    /// Which rules new texts follow; [`take_floating`] sets it each frame from the renderer.
    rules: FloatRules,
    /// This fight's heroes, from `CombatStarted`: damage on them is red under the client rules.
    party: BTreeSet<u32>,
    /// The latest `AbilityUsed`: its tick, its unit, and whether it was a basic attack.
    last_ability: Option<(Tick, u32, bool)>,
}

impl Default for Floating {
    fn default() -> Self {
        Self {
            slots: vec![None; FLOAT_POOL],
            serial: 0,
            lanes: BTreeMap::new(),
            rules: FloatRules::Game,
            party: BTreeSet::new(),
            last_ability: None,
        }
    }
}

impl Floating {
    pub const fn rules(&self) -> FloatRules {
        self.rules
    }

    pub fn set_rules(&mut self, rules: FloatRules) {
        self.rules = rules;
    }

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
    ///
    /// `content` tells a basic attack from a spell, for the client rules' white and gold: a `Damage` is
    /// white when the latest `AbilityUsed` has its tick and source and names a `basic_attack` ability (a
    /// tick runs its auras before anyone acts, and an ability's damage follows its `AbilityUsed`).
    pub fn on_event(&mut self, event: &Event, content: &ContentDb, cut: bool) {
        let client = self.rules == FloatRules::Client;
        let (unit, amount, kind, school, crit) = match &event.kind {
            // Unit ids start again with each fight.
            EventKind::CombatStarted { units, .. } => {
                self.clear();
                self.party = units
                    .iter()
                    .filter(|unit| unit.team == Team::Party)
                    .map(|unit| unit.unit.0)
                    .collect();
                return;
            }
            EventKind::AbilityUsed { unit, ability, .. } => {
                self.last_ability = Some((event.tick, unit.0, is_basic_attack(content, ability)));
                return;
            }
            EventKind::Damage {
                source,
                target,
                amount,
                school,
                crit,
                absorbed,
                ..
            } => {
                let kind = if client {
                    let style = match (*amount, *absorbed, *crit) {
                        (0, 0, _) => return,
                        (0, _, _) => FloatStyle::Word,
                        (_, _, true) => FloatStyle::Crit,
                        (_, _, false) => FloatStyle::Number,
                    };
                    let colour = if self.party.contains(&target.0) {
                        ClientColour::Red
                    } else if self.last_ability == Some((event.tick, source.0, true)) {
                        ClientColour::White
                    } else {
                        ClientColour::Gold
                    };
                    FloatKind::Client { style, colour }
                } else {
                    FloatKind::Damage {
                        absorbed: *absorbed,
                    }
                };
                (target.0, *amount, kind, *school, *crit)
            }
            EventKind::Heal {
                target,
                amount,
                school,
                crit,
                overheal,
                ..
            } => {
                let kind = if client {
                    if *amount == 0 {
                        return;
                    }
                    FloatKind::Client {
                        style: if *crit {
                            FloatStyle::Crit
                        } else {
                            FloatStyle::Number
                        },
                        colour: ClientColour::Heal,
                    }
                } else {
                    FloatKind::Heal {
                        overheal: *overheal,
                    }
                };
                (target.0, *amount, kind, *school, *crit)
            }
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

    /// Reads the head of each text that has none yet, or hands a client-rules text to the renderer (once,
    /// and it leaves the pool). Before the frame's events reach the scene, so every answer is as of the
    /// last frame.
    pub fn anchor(&mut self, fight: &FightScene, renderer: &mut dyn Renderer) {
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
            let Some(model) = fight.model_of(text.unit) else {
                *slot = None;
                continue;
            };
            if let Some(port) = text.port_text() {
                renderer.float_text(model, &port);
                *slot = None;
            } else {
                text.point = Some(renderer.anchor(model, Socket::Head));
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
        self.party.clear();
        self.last_ability = None;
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

/// Heads for the texts of the frame before, or their hand-over to a renderer that draws them. Ahead of
/// `scene::play_scene`.
pub(crate) fn anchor_floating(
    fight: Res<CurrentFight>,
    mut renderer: ResMut<ActiveRenderer>,
    mut floating: ResMut<Floating>,
) {
    floating.anchor(&fight.0, renderer.0.as_mut());
}

/// The rule set (`[PRES-041]`, `[PRES-128]`): the theme picks it, and the renderer says whether the client's
/// can be drawn. Native on a renderer that draws combat text takes the client's rules; Flat, or a renderer
/// that draws none (the stub), keeps the game's, drawn by the app.
pub const fn float_rules(theme: Theme, draws_combat_text: bool) -> FloatRules {
    match (theme, draws_combat_text) {
        (Theme::Native, true) => FloatRules::Client,
        _ => FloatRules::Game,
    }
}

/// What dispatch let out this frame, then the frame's game time. After `scene::play_scene`.
pub(crate) fn take_floating(
    time: Res<Time<Real>>,
    session: Res<Session>,
    content: Res<Content>,
    renderer: Res<ActiveRenderer>,
    theme: Res<ActiveTheme>,
    dispatch: Res<Dispatch>,
    mut floating: ResMut<Floating>,
) {
    // The one place the rule set is chosen.
    floating.set_rules(float_rules(theme.0, renderer.0.draws_combat_text()));
    let cut = dispatch.cut_animations;
    for event in dispatch.released() {
        floating.on_event(event, &content.0, cut);
    }
    floating.advance(time.delta_secs() * factor(session.speed()) as f32);
}

/// Each node over its text's head, through the engine's camera. With no window there is no viewport, so
/// every node stays hidden, as the stub's nameplates do; under the client rules the renderer draws the
/// texts, and every node is hidden.
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn draw_floating(
    floating: Res<Floating>,
    renderer: Res<ActiveRenderer>,
    ui_scale: Res<UiScale>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut nodes: Query<(&mut FloatingText, &mut Node, &mut Visibility, &Children)>,
    mut texts: Query<(&mut Text, &mut TextColor, &mut TextFont), With<FloatingWords>>,
) {
    if floating.rules() == FloatRules::Client {
        for (_, _, mut shown, _) in &mut nodes {
            shown.set_if_neq(Visibility::Hidden);
        }
        return;
    }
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
    use std::path::Path;
    use std::sync::{Arc, OnceLock};

    use idle_content::common::Resource;
    use idle_content::run::{HeldWeapons, Row};
    use idle_sim::events::{UnitSpawn, UnitVisual};
    use idle_sim::state::UnitId;

    use super::*;

    const STRIKE: &str = "ability:warrior.strike";
    const FIREBALL: &str = "ability:mage.fireball";

    fn db() -> &'static Arc<ContentDb> {
        static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
        DB.get_or_init(|| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
            Arc::new(idle_content::load_dir(path).expect("the base pack"))
        })
    }

    /// `kind` on tick 0.
    fn feed(floating: &mut Floating, kind: EventKind, cut: bool) {
        feed_at(floating, 0, kind, cut);
    }

    fn feed_at(floating: &mut Floating, tick: u64, kind: EventKind, cut: bool) {
        let event = Event {
            tick: Tick(tick),
            seq: 0,
            kind,
        };
        floating.on_event(&event, db(), cut);
    }

    fn spawn(unit: u32, team: Team) -> UnitSpawn {
        UnitSpawn {
            unit: UnitId(unit),
            team,
            row: Row::Front,
            index: 0,
            source: "creature:test".to_owned(),
            name: format!("Unit {unit}"),
            visual: UnitVisual::Creature {
                display_id: 1,
                held: HeldWeapons::default(),
            },
            level: 3,
            hp: 80,
            hp_max: 100,
            resource: Some(Resource::Mana),
            resource_now: 10,
            resource_max: 40,
            abilities: Vec::new(),
        }
    }

    /// A floating model under the client rules, in a fight where units 1 and 2 are the party's and 7 an
    /// enemy.
    fn client_fight() -> Floating {
        let mut floating = Floating::default();
        floating.set_rules(FloatRules::Client);
        feed(
            &mut floating,
            EventKind::CombatStarted {
                prepare: false,
                pack: "pack:x".to_owned(),
                units: vec![
                    spawn(1, Team::Party),
                    spawn(2, Team::Party),
                    spawn(7, Team::Enemy),
                ],
            },
            false,
        );
        floating
    }

    fn hit(source: u32, target: u32, amount: u32, crit: bool, absorbed: u32) -> EventKind {
        EventKind::Damage {
            source: UnitId(source),
            target: UnitId(target),
            amount,
            school: School::Fire,
            crit,
            absorbed,
            overkill: 0,
            hp: 1,
        }
    }

    fn mend(source: u32, target: u32, amount: u32, crit: bool, overheal: u32) -> EventKind {
        EventKind::Heal {
            source: UnitId(source),
            target: UnitId(target),
            amount,
            school: School::Holy,
            crit,
            overheal,
            hp: 1,
        }
    }

    fn used(unit: u32, ability: &str) -> EventKind {
        EventKind::AbilityUsed {
            unit: UnitId(unit),
            ability: ability.to_owned(),
            targets: Vec::new(),
        }
    }

    /// The one text there is, as the port would carry it, with its unit.
    fn only_port(floating: &Floating) -> (u32, idle_render::FloatText) {
        let text = only(floating);
        (text.unit, text.port_text().expect("a client text"))
    }

    fn port(words: &str, style: FloatStyle, rgb: [u8; 3]) -> idle_render::FloatText {
        idle_render::FloatText {
            words: words.to_owned(),
            style,
            rgb,
        }
    }

    // [PRES-041] Under the client rules every `Damage` and `Heal` floats over its target, and nothing else
    // does: a hero's damage over the enemy, an enemy's over the hero in red, a heal over whoever is healed
    // in green.
    #[test]
    fn client_rules_float_damage_and_heals_over_their_targets() {
        let cases = [
            (hit(1, 7, 50, false, 0), 7, CLIENT_GOLD),
            (hit(7, 1, 40, false, 0), 1, CLIENT_RED),
            (hit(7, 2, 40, false, 0), 2, CLIENT_RED),
            (mend(2, 1, 30, false, 0), 1, CLIENT_HEAL),
            (mend(7, 7, 30, false, 0), 7, CLIENT_HEAL),
        ];
        for (event, over, rgb) in cases {
            let mut floating = client_fight();
            feed(&mut floating, event.clone(), false);
            let (unit, text) = only_port(&floating);
            assert_eq!((unit, text.rgb), (over, rgb), "{event:?}");
        }
        let mut floating = client_fight();
        for event in [
            EventKind::AuraApplied {
                target: UnitId(1),
                aura: "aura:x".to_owned(),
                source: Some(UnitId(2)),
                stacks: 1,
                until: None,
            },
            EventKind::HpRegen {
                unit: UnitId(1),
                amount: 5,
                hp: 50,
            },
            used(1, STRIKE),
        ] {
            feed(&mut floating, event, false);
        }
        assert_eq!(floating.texts().count(), 0, "only damage and heals float");
        // A cut floats nothing under these rules too.
        feed(&mut floating, hit(1, 7, 50, false, 0), true);
        assert_eq!(floating.texts().count(), 0);
    }

    // [PRES-041] The client's words, styles and colours: a bare number, a crit by its style, `Absorb` for a
    // whole absorb, `+N` for a heal (overheal not shown apart); white for a basic attack in its own tick,
    // gold for anything else.
    #[test]
    fn client_rules_words_and_colours() {
        let alone = |event: EventKind| {
            let mut floating = client_fight();
            feed(&mut floating, event, false);
            only_port(&floating).1
        };
        assert_eq!(
            alone(hit(1, 7, 123, false, 0)),
            port("123", FloatStyle::Number, CLIENT_GOLD)
        );
        assert_eq!(
            alone(hit(1, 7, 123, true, 0)),
            port("123", FloatStyle::Crit, CLIENT_GOLD)
        );
        assert_eq!(
            alone(hit(1, 7, 80, false, 40)),
            port("80", FloatStyle::Number, CLIENT_GOLD)
        );
        assert_eq!(
            alone(hit(1, 7, 0, false, 55)),
            port("Absorb", FloatStyle::Word, CLIENT_GOLD)
        );
        assert_eq!(
            alone(hit(7, 1, 0, false, 55)),
            port("Absorb", FloatStyle::Word, CLIENT_RED)
        );
        assert_eq!(
            alone(mend(2, 1, 300, true, 120)),
            port("+300", FloatStyle::Crit, CLIENT_HEAL)
        );
        assert_eq!(
            alone(mend(2, 1, 300, false, 0)),
            port("+300", FloatStyle::Number, CLIENT_HEAL)
        );
        // Nothing to say: no text.
        for event in [hit(1, 7, 0, false, 0), mend(2, 1, 0, false, 0)] {
            let mut floating = client_fight();
            feed(&mut floating, event, false);
            assert_eq!(floating.texts().count(), 0);
        }

        let colour_after = |steps: &[(u64, EventKind)]| {
            let mut floating = client_fight();
            for (tick, event) in steps {
                feed_at(&mut floating, *tick, event.clone(), false);
            }
            floating
                .texts()
                .last()
                .and_then(FloatText::port_text)
                .expect("a text")
                .rgb
        };
        // A basic attack, then its damage in the same tick: white.
        assert_eq!(
            colour_after(&[(5, used(1, STRIKE)), (5, hit(1, 7, 10, false, 0))]),
            CLIENT_WHITE
        );
        // A crit basic attack is white too: a crit is its pop.
        assert_eq!(
            colour_after(&[(5, used(1, STRIKE)), (5, hit(1, 7, 10, true, 0))]),
            CLIENT_WHITE
        );
        // A spell: gold.
        assert_eq!(
            colour_after(&[(5, used(1, FIREBALL)), (5, hit(1, 7, 10, false, 0))]),
            CLIENT_GOLD
        );
        // A basic attack last tick, then a periodic tick this tick: gold.
        assert_eq!(
            colour_after(&[(5, used(1, STRIKE)), (6, hit(1, 7, 10, false, 0))]),
            CLIENT_GOLD
        );
        // Someone else's basic attack this tick: gold.
        assert_eq!(
            colour_after(&[(5, used(2, STRIKE)), (5, hit(1, 7, 10, false, 0))]),
            CLIENT_GOLD
        );
        // A basic attack on a hero: red all the same.
        assert_eq!(
            colour_after(&[(5, used(7, STRIKE)), (5, hit(7, 1, 10, false, 0))]),
            CLIENT_RED
        );
    }

    // [PRES-041] A new fight forgets the last one's party and abilities.
    #[test]
    fn client_rules_forget_the_last_fight() {
        let mut floating = client_fight();
        feed_at(&mut floating, 5, used(1, STRIKE), false);
        feed_at(
            &mut floating,
            5,
            EventKind::CombatStarted {
                prepare: false,
                pack: "pack:y".to_owned(),
                units: vec![spawn(7, Team::Party), spawn(1, Team::Enemy)],
            },
            false,
        );
        feed_at(&mut floating, 5, hit(1, 7, 10, false, 0), false);
        feed_at(&mut floating, 5, hit(7, 1, 10, false, 0), false);
        let colours: Vec<[u8; 3]> = floating
            .texts()
            .filter_map(FloatText::port_text)
            .map(|text| text.rgb)
            .collect();
        assert_eq!(colours, vec![CLIENT_RED, CLIENT_GOLD]);
    }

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
            feed(&mut floating, event.clone(), false);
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
        feed(&mut floating, damage(1, 5, false, 0), false);
        assert_eq!(only(&floating).school, School::Fire, "the school's colour");
    }

    // Spec 10 §3.4: a skip or catch-up's last stage shows no text, and a new fight forgets the last one's.
    #[test]
    fn a_cut_shows_nothing_and_a_fight_starts_clear() {
        let mut floating = Floating::default();
        feed(&mut floating, damage(1, 5, false, 0), true);
        assert_eq!(floating.texts().count(), 0);
        feed(&mut floating, damage(1, 5, false, 0), false);
        feed(
            &mut floating,
            EventKind::CombatStarted {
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
            feed(
                &mut floating,
                damage(amount % 4, amount + 1, false, 0),
                false,
            );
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
        feed(&mut floating, damage(1, 5, false, 0), false);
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
            feed(&mut floating, damage(1, 5, false, 0), false);
        }
        feed(&mut floating, damage(2, 5, false, 0), false);
        let lanes: Vec<(u32, u8)> = floating.texts().map(|t| (t.unit, t.lane)).collect();
        assert_eq!(lanes, vec![(1, 0), (1, 1), (1, 2), (1, 0), (2, 0)]);
        let staggers: Vec<f32> = floating.texts().map(FloatText::stagger).collect();
        assert!(staggers[1] > 0.0 && staggers[2] < 0.0 && staggers[0].abs() < f32::EPSILON);
    }

    // [PRES-041] [PRES-128] issue #36: the theme picks the rules; only a renderer that draws combat text
    // can take the client's, so the stub keeps the game's whatever the theme.
    #[test]
    fn the_theme_picks_the_float_rules() {
        assert_eq!(float_rules(Theme::Native, true), FloatRules::Client);
        assert_eq!(float_rules(Theme::Flat, true), FloatRules::Game);
        assert_eq!(float_rules(Theme::Native, false), FloatRules::Game);
        assert_eq!(float_rules(Theme::Flat, false), FloatRules::Game);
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

        /// From the main menu to the summary of a Ragefire Chasm run at 2×, with a holy priest and auto-pick.
        fn play_ragefire(app: &mut App) {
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
                    "name": "Floater", "race": "race:undead", "class": "class:priest",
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
            issue(app, Command::SetSpeed { speed: Speed::X2 });
            issue(
                app,
                command(
                    r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
                ),
            );
            until(app, "the run's end", |app| {
                run_state(app) == Some(RunState::Summary)
            });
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

            play_ragefire(&mut app);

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

        /// What the client-rules watch saw, over the run.
        #[derive(Resource, Default)]
        struct Handed {
            log_at: usize,
            /// The client texts waiting before the hand-over: slot, unit, and the text as the port carries it.
            waiting: Vec<(usize, u32, idle_render::FloatText)>,
            last_serial: u64,
            /// `Damage` and `Heal` let out with no cut that have something to say.
            qualifying: u64,
            made: u64,
            sent: u64,
            colours: BTreeSet<[u8; 3]>,
            hero_heals: u64,
            hero_hurts: u64,
            problems: Vec<String>,
        }

        /// Before the hand-over: what waits to be handed.
        fn before_hand(floating: Res<Floating>, log: Res<Log>, mut handed: ResMut<Handed>) {
            handed.log_at = log.0.len();
            let mut waiting = Vec::new();
            for (slot, text) in floating.slots().iter().enumerate() {
                let Some(text) = text else { continue };
                match text.port_text() {
                    Some(port) if text.point.is_none() => waiting.push((slot, text.unit, port)),
                    _ => handed
                        .problems
                        .push(format!("a game-rules or anchored text {text:?}")),
                }
            }
            handed.waiting = waiting;
        }

        /// After it: each text that left its slot went to its target's model, once, in slot order, and
        /// none went while the swirl stages a fight.
        fn after_hand(
            fight: Res<CurrentFight>,
            floating: Res<Floating>,
            log: Res<Log>,
            mut handed: ResMut<Handed>,
        ) {
            let calls: Vec<(idle_render::ModelHandle, idle_render::FloatText)> = log
                .0
                .calls_since(handed.log_at)
                .iter()
                .filter_map(|call| match call {
                    RenderCall::FloatText { model, text } => Some((*model, text.clone())),
                    _ => None,
                })
                .collect();
            if fight.0.staging() && !calls.is_empty() {
                handed.problems.push("a text sent while staging".to_owned());
            }
            let mut wanted = Vec::new();
            let mut hero_heals = 0;
            let mut hero_hurts = 0;
            let mut problems = Vec::new();
            for (slot, unit, text) in &handed.waiting {
                if floating.slots()[*slot].is_some() {
                    continue;
                }
                if let Some(model) = fight.0.model_of(*unit) {
                    wanted.push((model, text.clone()));
                    if floating.party.contains(unit) {
                        match text.rgb {
                            CLIENT_HEAL => hero_heals += 1,
                            CLIENT_RED => hero_hurts += 1,
                            other => problems.push(format!("{other:?} over a hero")),
                        }
                    }
                }
            }
            if calls != wanted {
                problems.push(format!("sent {calls:?} for {wanted:?}"));
            }
            for (_, text) in &calls {
                handed.colours.insert(text.rgb);
            }
            handed.hero_heals += hero_heals;
            handed.hero_hurts += hero_hurts;
            handed.problems.extend(problems);
            handed.sent += calls.len() as u64;
        }

        /// Right after the frame's texts are made: one per released event that has something to say, over
        /// its target, under the client rules.
        fn client_texts_made(
            dispatch: Res<Dispatch>,
            floating: Res<Floating>,
            mut handed: ResMut<Handed>,
        ) {
            if floating.rules() != FloatRules::Client {
                handed.problems.push("not the client rules".to_owned());
            }
            let wanted: Vec<u32> = dispatch
                .released()
                .iter()
                .filter_map(|event| match &event.kind {
                    EventKind::Damage {
                        target,
                        amount,
                        absorbed,
                        ..
                    } if *amount > 0 || *absorbed > 0 => Some(target.0),
                    EventKind::Heal { target, amount, .. } if *amount > 0 => Some(target.0),
                    _ => None,
                })
                .collect();
            let from = handed.last_serial;
            let mut made: Vec<&FloatText> =
                floating.texts().filter(|text| text.serial > from).collect();
            made.sort_by_key(|text| text.serial);
            let made_units: Vec<u32> = made.iter().map(|text| text.unit).collect();
            if dispatch.cut_animations {
                if !made.is_empty() {
                    handed
                        .problems
                        .push(format!("{} texts in a cut", made.len()));
                }
            } else {
                handed.qualifying += wanted.len() as u64;
                let tail = wanted.len().saturating_sub(FLOAT_POOL);
                if made_units != wanted[tail..] {
                    handed.problems.push(format!(
                        "made over {made_units:?} for {:?}",
                        &wanted[tail..]
                    ));
                }
            }
            if made.iter().any(|text| text.port_text().is_none()) {
                handed.problems.push("a game-rules text".to_owned());
            }
            handed.made += made.len() as u64;
            handed.last_serial = handed
                .last_serial
                .max(floating.texts().map(|text| text.serial).max().unwrap_or(0));
        }

        /// At the frame's end: no overlay node shows.
        fn overlay_hidden(
            nodes: Query<&Visibility, With<FloatingText>>,
            mut handed: ResMut<Handed>,
        ) {
            if nodes.iter().any(|shown| *shown != Visibility::Hidden) {
                handed.problems.push("an overlay node shows".to_owned());
            }
        }

        /// The app with a client to read (a skin whose parts never load is enough for the theme) and the
        /// Theme preference set to `look`.
        fn with_client(app: &mut App, look: Theme) {
            app.insert_resource(crate::ui::UiSkin::load(|_| None));
            app.world_mut()
                .resource_mut::<crate::saves::prefs::Prefs>()
                .theme = look;
        }

        // [PRES-041] [PRES-128] [PRES-100] issue #36: in the Native theme, on a renderer that draws combat
        // text, the app picks the client rules, makes one text per released `Damage` and `Heal` with
        // something to say (none in a cut), and hands each to its target's model once, on a later frame
        // than its event and never while the swirl stages a fight; heroes get green heals and red damage
        // taken; every overlay node stays hidden.
        #[test]
        fn native_floats_by_the_client_rules() {
            let recording = RecordingRenderer::drawing_combat_text();
            let log = recording.log();
            let mut app = build(AppConfig {
                headless: true,
                content: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")),
                seed: Some(1),
                ..AppConfig::default()
            });
            with_client(&mut app, Theme::Native);
            app.insert_resource(ActiveRenderer(Box::new(recording)))
                .insert_resource(Log(log.clone()))
                .init_resource::<Handed>()
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    50,
                )))
                .add_systems(
                    Update,
                    (
                        before_hand
                            .before(anchor_floating)
                            .run_if(in_state(AppState::Run)),
                        after_hand
                            .after(anchor_floating)
                            .before(crate::scene::play_scene)
                            .run_if(in_state(AppState::Run)),
                        client_texts_made
                            .after(take_floating)
                            .before(draw_floating)
                            .run_if(in_state(AppState::Run)),
                    ),
                )
                .add_systems(Last, overlay_hidden);
            app.finish();
            app.cleanup();
            play_ragefire(&mut app);

            let handed = app.world().resource::<Handed>();
            eprintln!(
                "{} qualifying, {} made, {} sent, {} hero heals, {} hero hurts, colours {:?}",
                handed.qualifying,
                handed.made,
                handed.sent,
                handed.hero_heals,
                handed.hero_hurts,
                handed.colours
            );
            assert!(
                handed.problems.is_empty(),
                "{} problems, first {:?}",
                handed.problems.len(),
                handed.problems.first()
            );
            assert!(handed.made > 400, "{} texts", handed.made);
            assert!(handed.made <= handed.qualifying);
            // A text whose target has no model is dropped, as under the game rules; nearly all are sent.
            assert!(
                handed.sent * 10 >= handed.made * 9,
                "{} of {} sent",
                handed.sent,
                handed.made
            );
            for colour in [CLIENT_WHITE, CLIENT_GOLD, CLIENT_RED, CLIENT_HEAL] {
                assert!(handed.colours.contains(&colour), "{colour:?} never sent");
            }
            assert!(handed.hero_heals > 0 && handed.hero_hurts > 0);
        }

        // [PRES-041] [PRES-128] [PRES-100] issue #36: in the Flat theme the same renderer, which could draw
        // the client's text, is handed none: the app keeps the game rules (each event's own amount,
        // absorbed, overheal and crit, as on the stub), reads each text's head itself, and draws its own
        // nodes.
        #[test]
        fn flat_floats_by_the_game_rules() {
            let recording = RecordingRenderer::drawing_combat_text();
            let log = recording.log();
            let mut app = build(AppConfig {
                headless: true,
                content: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")),
                seed: Some(1),
                ..AppConfig::default()
            });
            with_client(&mut app, Theme::Flat);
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

            play_ragefire(&mut app);

            assert_eq!(app.world().resource::<ActiveTheme>().0, Theme::Flat);
            assert_eq!(app.world().resource::<Floating>().rules(), FloatRules::Game);
            let handed = log
                .calls()
                .iter()
                .filter(|call| matches!(call, RenderCall::FloatText { .. }))
                .count();
            assert_eq!(handed, 0, "no text is handed to the renderer");
            let watch = app.world().resource::<Watch>();
            assert!(
                watch.problems.is_empty(),
                "{} problems, first {:?}",
                watch.problems.len(),
                watch.problems.first()
            );
            assert!(watch.texts > 400, "{} texts", watch.texts);
            assert!(watch.anchored > 0, "heads were read");
        }
    }
}
