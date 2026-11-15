//! The renderer port: traits and plain data types the app uses to request 3D
//! work, with no implementation and no Bevy types in its signatures.
//!
//! Implements spec 01 §4.3, spec 10 §3.3 and §4, and ADR-0006.
//! Tags: ARCH-030, PRES-010, PRES-013.
//!
//! # Units
//!
//! Every position is in WoW yards on the client's world axes: +x north, +y west,
//! +z up. Every yaw is in radians, 0 facing +x, turning towards +y, as the
//! client's and vmangos' orientations are. Converting to a renderer's own axes
//! and scale belongs to that renderer's adapter.
//!
//! # Handles
//!
//! A call that starts work returns a handle at once, and the work finishes later
//! (`poll_events`). A stale or unknown handle is ignored rather than a panic
//! (`[PRES-013]`), and `anchor` then answers the origin.

#[cfg(feature = "path-json")]
pub mod arena;
mod path;
#[cfg(feature = "path-json")]
mod path_file;
mod recording;
pub mod tile;

pub use path::{CameraBlend, camera_on_path, point_on_path};
#[cfg(feature = "path-json")]
pub use path_file::{ArenaFloor, ArenaOverride, DungeonPath, PathError, PathSegment};
pub use recording::{RecordingRenderer, RenderCall, RenderLog};

/// A loaded or loading interior.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InteriorHandle(pub u32);

/// A spawned character or creature model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModelHandle(pub u32);

/// A running spell or aura visual.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FxHandle(pub u32);

/// An image, which the implementation's registry maps to its own image type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ImageHandle(pub u32);

/// Where a model stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub pos: [f32; 3],
    pub yaw: f32,
}

/// A camera placed by position and target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPose {
    pub pos: [f32; 3],
    pub look_at: [f32; 3],
    /// The vertical field of view, whatever the window's shape.
    pub fov_deg: f32,
    /// [PRES-123] Where the world stands between `look_at` and `pos`, the eye stops at the first
    /// wall or ceiling, as the client's camera does, closer and still looking at `look_at`. A
    /// renderer with no world to hit (the stub) draws `pos` as it is.
    pub pull_in: bool,
}

/// One point of a walk path (spec 10 §4). `camera` overrides the chase camera here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waypoint {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub camera: Option<CameraPose>,
}

/// The chase camera's place relative to the point it follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraOffset {
    /// Yards behind, against the waypoint's facing.
    pub back: f32,
    /// Yards above.
    pub up: f32,
    /// The vertical field of view.
    pub fov_deg: f32,
}

/// A model's attachment point, for effects and nameplates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Socket {
    Head,
    Chest,
    HandR,
    Feet,
}

/// A unit's floating name, for a renderer that draws names itself (`ModelRenderer::draws_names`,
/// `[PRES-127]`): its lines, top first (the name, then a guild hero's `<Guild>`), and its tone. Colours
/// are the renderer's.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitName {
    pub lines: Vec<String>,
    pub tone: NameTone,
}

/// Which side a floating name is on, which picks its colour (`[PRES-127]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NameTone {
    /// A hero: the party.
    Party,
    /// An enemy.
    Hostile,
}

/// One floating combat text, for a renderer that draws combat text itself
/// (`ModelRenderer::draws_combat_text`, `[PRES-041]`): its words, its style and its colour. The app
/// decides all three under its client rules; the renderer decides how it rises, fades and is sized.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FloatText {
    pub words: String,
    pub style: FloatStyle,
    /// Plain sRGB bytes.
    pub rgb: [u8; 3],
}

/// How a floating combat text moves (`[PRES-041]`), as the 1.12 client's world-text categories.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FloatStyle {
    /// A number that rises and fades.
    Number,
    /// A crit: it pops and does not rise.
    Crit,
    /// A word, such as `Absorb`.
    Word,
}

/// A client WMO path, such as `world/wmo/dungeon/az_deadmines/az_deadmines_b.wmo`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WmoRef(pub String);

/// What an interior is, as `DungeonDef.interior` holds it. An engine may load
/// interiors by map and another by WMO, so the port carries both.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InteriorRef {
    /// `Map.dbc` id.
    pub map_id: u32,
    /// The map's main building: a WMO-only map's one WMO, or on a tiled map the one the walk starts
    /// in, among others its ADTs place. Not the whole of what a map shows (spec 13 §6).
    pub wmo: WmoRef,
}

/// A `CreatureDisplayInfo.dbc` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DisplayId(pub u32);

/// An icon's client file stem, such as `INV_Sword_04`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IconRef(pub String);

/// A content id for a spell visual. The implementation maps it to client effects
/// or a stub colour.
///
/// Two forms (spec 10's change log, task 4.3.5): `visual:<SpellVisual.dbc id>`, and `school:<school>`
/// for what content has no visual for, which only says the school. On the second the stub draws the
/// school's colour and an engine draws nothing; it is not an asset failure.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SpellVisualRef(pub String);

impl SpellVisualRef {
    const VISUAL: &'static str = "visual:";
    const SCHOOL: &'static str = "school:";

    /// A client `SpellVisual.dbc` row.
    pub fn visual(id: u32) -> Self {
        Self(format!("{}{id}", Self::VISUAL))
    }

    /// No client visual, only a school, as content writes it (`fire`).
    pub fn school(school: &str) -> Self {
        Self(format!("{}{school}", Self::SCHOOL))
    }

    /// The row a `visual:<id>` names.
    pub fn visual_id(&self) -> Option<u32> {
        self.0.strip_prefix(Self::VISUAL)?.parse().ok()
    }

    /// The school a `school:<school>` names.
    pub fn school_name(&self) -> Option<&str> {
        self.0.strip_prefix(Self::SCHOOL)
    }
}

/// Which part of a spell visual plays on its caster (task 4.8.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CastPart {
    /// While the cast lasts: the client's precast kit, or a channel's with none. It holds until
    /// `stop_fx`.
    Hold,
    /// The moment the spell goes: the client's cast kit, which ends itself.
    Release,
}

/// A WoW `AnimationData.dbc` id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnimationId(pub u16);

/// The rows spec 10 §3.5 and §3.6 play. [`AnimationId::TABLE`] has the client's name for each.
impl AnimationId {
    pub const STAND: Self = Self(0);
    pub const DEATH: Self = Self(1);
    pub const WALK: Self = Self(4);
    pub const RUN: Self = Self(5);
    pub const RISE: Self = Self(7);
    pub const COMBAT_WOUND: Self = Self(9);
    pub const ATTACK_UNARMED: Self = Self(16);
    pub const ATTACK_1H: Self = Self(17);
    pub const ATTACK_2H: Self = Self(18);
    pub const ATTACK_2HL: Self = Self(19);
    pub const ATTACK_BOW: Self = Self(46);
    pub const ATTACK_RIFLE: Self = Self(49);
    pub const READY_SPELL_DIRECTED: Self = Self(51);
    pub const READY_SPELL_OMNI: Self = Self(52);
    pub const SPELL_CAST_DIRECTED: Self = Self(53);
    pub const SPELL_CAST_OMNI: Self = Self(54);
    pub const BATTLE_ROAR: Self = Self(55);
    pub const ATTACK_THROWN: Self = Self(107);
    pub const CHANNEL_CAST_DIRECTED: Self = Self(124);
    pub const CHANNEL_CAST_OMNI: Self = Self(125);

    /// Every id above, with the name `AnimationData.dbc` gives it. A renderer with its own
    /// animations covers these; a model with no clip for one plays Stand. The two `READY_SPELL` rows
    /// are the loops a cast holds and the two `CHANNEL_CAST` rows the loops a channel holds; the rest
    /// of the casts and attacks are one-shots.
    pub const TABLE: [(Self, &'static str); 20] = [
        (Self::STAND, "Stand"),
        (Self::DEATH, "Death"),
        (Self::WALK, "Walk"),
        (Self::RUN, "Run"),
        (Self::RISE, "Rise"),
        (Self::COMBAT_WOUND, "CombatWound"),
        (Self::ATTACK_UNARMED, "AttackUnarmed"),
        (Self::ATTACK_1H, "Attack1H"),
        (Self::ATTACK_2H, "Attack2H"),
        (Self::ATTACK_2HL, "Attack2HL"),
        (Self::ATTACK_BOW, "AttackBow"),
        (Self::ATTACK_RIFLE, "AttackRifle"),
        (Self::READY_SPELL_DIRECTED, "ReadySpellDirected"),
        (Self::READY_SPELL_OMNI, "ReadySpellOmni"),
        (Self::SPELL_CAST_DIRECTED, "SpellCastDirected"),
        (Self::SPELL_CAST_OMNI, "SpellCastOmni"),
        (Self::BATTLE_ROAR, "BattleRoar"),
        (Self::ATTACK_THROWN, "AttackThrown"),
        (Self::CHANNEL_CAST_DIRECTED, "ChannelCastDirected"),
        (Self::CHANNEL_CAST_OMNI, "ChannelCastOmni"),
    ];
}

/// A `ChrRaces.dbc` id, which is `races.json`'s `display.race_id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChrRaceId(pub u32);

/// A class's content id, such as `class:warrior`. It chooses the stub's colour.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClassRef(pub String);

/// A character's looks, as plain integers. This is the port's own type: the
/// port depends on no workspace crate, so the app copies `idle-sim`'s
/// `Appearance` field by field (spec 02 §8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Appearance {
    pub gender: u8,
    pub skin: u8,
    pub face: u8,
    pub hair_style: u8,
    pub hair_color: u8,
    pub facial_feature: u8,
}

/// How many gear slots `EquipmentVisuals` has, the size of `idle-content`'s `Slot`.
pub const N_SLOTS: usize = 17;

/// Item display ids, indexed in the order of `idle-content`'s `Slot`. `None` is an
/// empty slot, or an item with no display id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EquipmentVisuals {
    pub items: [Option<u32>; N_SLOTS],
}

/// What a creature holds in each hand, as item display ids. A "weapon" can also be a torch
/// or a shield. `None` is an empty hand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HeldVisuals {
    pub main_hand: Option<u32>,
    pub off_hand: Option<u32>,
    pub ranged: Option<u32>,
}

/// What a model looks like.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CharacterVisual {
    Creature {
        display: DisplayId,
        held: HeldVisuals,
    },
    Character {
        race: ChrRaceId,
        class: ClassRef,
        appearance: Appearance,
        visuals: EquipmentVisuals,
    },
}

impl CharacterVisual {
    /// A creature with nothing in its hands.
    pub fn creature(display: DisplayId) -> Self {
        Self::Creature {
            display,
            held: HeldVisuals::default(),
        }
    }
}

/// Something that finished or failed since the last `poll_events`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RenderEvent {
    InteriorReady(InteriorHandle),
    ModelReady(ModelHandle),
    /// A file could not be used, and whatever needed it has degraded (`[PRES-013]`).
    AssetFailed {
        path: String,
    },
}

/// The renderer's part of the diagnostics panel (spec 10 §3.10).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RenderDiagnostics {
    /// GPU adapter name and backend, or empty when there is none.
    pub adapter: String,
    /// `None` where the platform does not report it.
    pub memory_bytes: Option<u64>,
    pub interiors: u32,
    pub models: u32,
    pub fx: u32,
    pub images: u32,
    pub assets_failed: u32,
}

/// Interiors and the camera.
pub trait WorldRenderer {
    /// Starts loading. `RenderEvent::InteriorReady` follows, or `AssetFailed` and a
    /// stub floor (`[PRES-013]`).
    fn load_interior(&mut self, interior: &InteriorRef) -> InteriorHandle;
    fn unload_interior(&mut self, h: InteriorHandle);
    /// Moves the camera to `pose` over `blend_secs`, from wherever it is, or at once for 0.
    /// [`CameraBlend`] works this out, so every implementation blends the same way.
    fn set_camera(&mut self, pose: CameraPose, blend_secs: f32);
    /// Puts the camera `progress_bp` basis points (0 to 10000) along `path`: at that
    /// point's authored `Waypoint.camera` if it has one, otherwise at `offset`
    /// from it. An empty path leaves the camera where it is. [`camera_on_path`] works this
    /// out, so every implementation places it the same way.
    fn camera_follow_path(&mut self, path: &[Waypoint], progress_bp: u32, offset: CameraOffset);
    /// A hook only in v1.
    fn set_ambience(&mut self, zone: &str);
    /// Where a port point is in the engine's own world, on Bevy's axes (+y up), so the app can put UI
    /// over the scene through the engine's camera, as floating combat text does (spec 10 §3.6). Plain
    /// floats, so the port still names no Bevy type; the conversion is the adapter's (see *Units*). A
    /// pure mapping, the same on every frame.
    fn scene_point(&self, point: [f32; 3]) -> [f32; 3];
    /// Whether the camera shakes as the 1.12 client's does, on footfalls, death thuds and spells
    /// (`[PRES-131]`). On until told otherwise; the app calls it at start and on each change of
    /// Settings' *Camera shake*. Off stops new shakes and ends live ones at once. The default
    /// ignores it: a renderer that draws no shake has nothing to switch.
    fn set_camera_shake(&mut self, on: bool) {
        let _ = on;
    }
}

/// Character and creature models.
pub trait ModelRenderer {
    /// Starts loading. `RenderEvent::ModelReady` follows, or `AssetFailed` and a
    /// capsule (`[PRES-013]`). `nameplate` is the unit's name, for logs and tests;
    /// no renderer draws it: floating names come through [`ModelRenderer::set_name`] on a renderer that
    /// draws them, and the app floats them itself on any other (`[PRES-127]`).
    fn spawn(&mut self, visual: &CharacterVisual, nameplate: &str, pose: Pose) -> ModelHandle;
    fn set_pose(&mut self, h: ModelHandle, pose: Pose, tween_secs: f32);
    /// A loop runs until the next call. A one-shot plays once and returns to
    /// `AnimationId::STAND`, except `AnimationId::DEATH`, which holds its last frame
    /// until the next call.
    fn play_animation(&mut self, h: ModelHandle, anim: AnimationId, looped: bool);
    fn set_visible(&mut self, h: ModelHandle, visible: bool);
    /// Draws the model over the world, so no ground, wall, fog or swirl hides or dims it, as the
    /// Guild Hall's party floats in front of its portal view (`[PRES-122]`). `false` puts it back in
    /// the world. A renderer with nothing in front of its models may ignore this, as the default does.
    fn set_in_front(&mut self, h: ModelHandle, in_front: bool) {
        let _ = (h, in_front);
    }
    /// Draws the model alone through a camera of its own at `studio` (its place and optic, never the
    /// world camera's), over the world and under the app's UI, with no fog, and lit by a fixed studio
    /// light where the renderer has lights, so nothing the world camera looks at moves, turns or
    /// relights it, as the Heroes tab's hero stands in their frame (`[PRES-125]`, issue #28). Every
    /// model in the studio shares one studio camera, at the last pose given. `None` puts it back in the
    /// world. A renderer that cannot may ignore this, as the default does.
    fn set_studio(&mut self, h: ModelHandle, studio: Option<CameraPose>) {
        let _ = (h, studio);
    }
    /// `true` if [`ModelRenderer::set_name`] draws: the renderer floats unit names in its own scene, the
    /// 1.12 client's way, and the app draws no overlay for them (`[PRES-127]`). The default cannot.
    fn draws_names(&self) -> bool {
        false
    }
    /// Shows `name` over `h` until the next call; `None` takes it off. A stale handle is ignored, and a
    /// despawn takes the name with the model. The app calls it only when a name changes (`[PRES-100]`),
    /// and only where [`ModelRenderer::draws_names`] says so; the default ignores it.
    fn set_name(&mut self, h: ModelHandle, name: Option<&UnitName>) {
        let _ = (h, name);
    }
    /// `true` if [`ModelRenderer::float_text`] draws: the renderer floats combat text in its own scene,
    /// the 1.12 client's way; the app then picks its client rules and draws no overlay text
    /// (`[PRES-041]`, issue #35). The default cannot.
    fn draws_combat_text(&self) -> bool {
        false
    }
    /// Floats `text` over `h` once; the renderer owns its life from then on. A stale handle is ignored.
    /// The app calls it only where [`ModelRenderer::draws_combat_text`] says so; the default ignores it.
    fn float_text(&mut self, h: ModelHandle, text: &FloatText) {
        let _ = (h, text);
    }
    fn despawn(&mut self, h: ModelHandle);
    fn anchor(&self, h: ModelHandle, socket: Socket) -> [f32; 3];
    /// The model's standing height in yards, from its feet to the top of its authored box, scale
    /// included, so the app can size each model by its own (`[PRES-122]`). `None` until the renderer
    /// knows it, for a stale handle, or for a renderer that cannot say, as the default does. It is
    /// the authored box, so it does not move with an animation.
    fn height(&self, h: ModelHandle) -> Option<f32> {
        let _ = h;
        None
    }
}

/// Spell and aura visuals.
pub trait FxRenderer {
    fn spawn_spell_visual(
        &mut self,
        fx: &SpellVisualRef,
        from: [f32; 3],
        to: [f32; 3],
        secs: f32,
    ) -> FxHandle;
    fn attach_aura_visual(&mut self, h: ModelHandle, fx: &SpellVisualRef) -> FxHandle;
    /// The caster's side of a visual on model `h`: a [`CastPart::Hold`] lasts until `stop_fx`, and a
    /// [`CastPart::Release`] ends itself, though `stop_fx` on it is harmless. `targets` are the models
    /// the spell reaches, in order, for a visual that runs a beam from the caster through each in turn
    /// (Chain Heal, Drain Life); empty for none, and a stale one is left out.
    fn cast_visual(
        &mut self,
        h: ModelHandle,
        fx: &SpellVisualRef,
        part: CastPart,
        targets: &[ModelHandle],
    ) -> FxHandle;
    fn stop_fx(&mut self, h: FxHandle);
}

/// Images for the UI. A missing icon is a letter tile (`[PRES-013]`).
pub trait IconProvider {
    fn icon(&mut self, icon: &IconRef) -> ImageHandle;
    /// `class` and `race` are content ids.
    fn class_portrait(&mut self, class: &str, race: &str) -> ImageHandle;
}

/// A whole renderer, which the app holds as `Box<dyn Renderer>`.
///
/// `Send + Sync` lets that box be a plain Bevy resource. An implementation keeps
/// what the port needs (a queue of requests, a copy of what it answers) as plain
/// data, and its own systems move that to and from the engine.
pub trait Renderer:
    WorldRenderer + ModelRenderer + FxRenderer + IconProvider + Send + Sync
{
    /// `"stub"`, `"wenilla"`, or a test double's name.
    fn name(&self) -> &'static str;
    /// Takes the events since the last poll, oldest first.
    fn poll_events(&mut self) -> Vec<RenderEvent>;
    fn diagnostics(&self) -> RenderDiagnostics;
}
