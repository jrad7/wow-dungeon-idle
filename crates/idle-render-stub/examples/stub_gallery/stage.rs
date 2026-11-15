//! One scene that makes every call on the port, for the screenshot in `main.rs` and for the tests in
//! `tests/headless.rs`, which run it on `RecordingRenderer` and on the stub. Nothing here names the stub.

use std::f32::consts::PI;

use idle_render::{
    AnimationId, Appearance, CameraOffset, CameraPose, CastPart, CharacterVisual, ChrRaceId,
    ClassRef, DisplayId, EquipmentVisuals, FloatStyle, FloatText, FxHandle, IconRef,
    InteriorHandle, InteriorRef, ModelHandle, NameTone, Pose, Renderer, Socket, SpellVisualRef,
    UnitName, Waypoint, WmoRef,
};

/// How far the rows stand from the middle and apart, as spec 10 §3.6 has them.
const ROW_YARDS: f32 = 3.0;
const SPACING_YARDS: f32 = 1.5;

/// Long enough to be in the air in a screenshot taken after a slow start.
pub const BOLT_SECS: f32 = 6.0;

const MIDDLE: [f32; 3] = [15.0, 10.0, 5.0];
const FIREBALL: &str = "fx:fireball";
const FROST: &str = "fx:frost";
const SHADOW: &str = "fx:shadow_word";

/// What was left running.
#[allow(
    dead_code,
    reason = "the tests read these, and the screenshot does not"
)]
#[derive(Debug)]
pub struct Staged {
    pub interior: InteriorHandle,
    /// The party, then the enemies.
    pub party: Vec<ModelHandle>,
    pub enemies: Vec<ModelHandle>,
    pub bolts: Vec<FxHandle>,
    /// The auras on `party[0]`, then one on `enemies[0]`.
    pub auras: Vec<FxHandle>,
}

fn interior(wmo: &str) -> InteriorRef {
    InteriorRef {
        map_id: 36,
        wmo: WmoRef(wmo.to_owned()),
    }
}

fn hero(class: &str) -> CharacterVisual {
    CharacterVisual::Character {
        race: ChrRaceId(1),
        class: ClassRef(format!("class:{class}")),
        appearance: Appearance::default(),
        visuals: EquipmentVisuals::default(),
    }
}

fn waypoint(pos: [f32; 3], yaw: f32) -> Waypoint {
    Waypoint {
        pos,
        yaw,
        camera: None,
    }
}

/// Where a unit stands: `row` yards along x from the middle, the `index`th of `of` across.
fn place(row: f32, index: usize, of: usize, yaw: f32) -> Pose {
    let across = (index as f32 - (of as f32 - 1.0) / 2.0) * SPACING_YARDS;
    Pose {
        pos: [MIDDLE[0] + row, MIDDLE[1] + across, MIDDLE[2]],
        yaw,
    }
}

/// See the module docs.
pub fn stage(renderer: &mut dyn Renderer) -> Staged {
    let _ = renderer.name();

    // A dungeon before this one, whose bounds must not carry over.
    let old = renderer.load_interior(&interior("old.wmo"));
    renderer.unload_interior(old);

    let interior = renderer.load_interior(&interior("deadmines.wmo"));
    renderer.set_ambience("Deadmines");
    // The stub draws no shake (`[PRES-131]`); the call is a no-op it must take.
    renderer.set_camera_shake(true);
    let path = [
        waypoint([0.0, 0.0, MIDDLE[2]], 0.0),
        waypoint([30.0, 0.0, MIDDLE[2]], PI / 2.0),
        waypoint([30.0, 25.0, MIDDLE[2]], PI / 2.0),
    ];
    renderer.camera_follow_path(
        &path,
        2_500,
        CameraOffset {
            back: 6.0,
            up: 3.0,
            fov_deg: 44.1,
        },
    );
    renderer.set_camera(
        CameraPose {
            pos: [MIDDLE[0] - 24.0, MIDDLE[1], MIDDLE[2] + 11.0],
            look_at: [MIDDLE[0], MIDDLE[1], MIDDLE[2] + 1.0],
            fov_deg: 44.1,
            pull_in: false,
        },
        0.0,
    );

    // Each row is one of the port's animation families, and the names are long on purpose.
    let party: Vec<ModelHandle> = [
        (
            "warrior",
            "Bartholomew the Unyielding",
            AnimationId::ATTACK_1H,
        ),
        ("rogue", "Whisper of the Long Knife", AnimationId::ATTACK_2H),
        (
            "priest",
            "Sister Annelise Brightwood",
            AnimationId::READY_SPELL_OMNI,
        ),
        (
            "mage",
            "Archmage Theodric Vane",
            AnimationId::SPELL_CAST_DIRECTED,
        ),
        ("hunter", "Rangoth of the Barrens", AnimationId::ATTACK_BOW),
    ]
    .iter()
    .enumerate()
    .map(|(index, (class, name, anim))| {
        let row = if index < 2 {
            -ROW_YARDS
        } else {
            -2.0 * ROW_YARDS
        };
        let of = if index < 2 { 2 } else { 3 };
        let across = if index < 2 { index } else { index - 2 };
        let model = renderer.spawn(&hero(class), name, place(row, across, of, 0.0));
        renderer.play_animation(model, *anim, true);
        model
    })
    .collect();

    let enemies: Vec<ModelHandle> = [
        ("Defias Overseer of the Mine", AnimationId::ATTACK_1H),
        ("Defias Evoker of the Deep", AnimationId::CHANNEL_CAST_OMNI),
        ("Defias Watchman of the Gate", AnimationId::DEATH),
        ("Defias Pillager of Moonbrook", AnimationId::COMBAT_WOUND),
        ("Defias Taskmaster of the Docks", AnimationId::BATTLE_ROAR),
        ("Defias Henchman of the Ship", AnimationId::STAND),
    ]
    .iter()
    .enumerate()
    .map(|(index, (name, anim))| {
        let row = if index < 3 {
            ROW_YARDS
        } else {
            2.0 * ROW_YARDS
        };
        let visual = CharacterVisual::creature(DisplayId(184));
        let model = renderer.spawn(&visual, name, place(row, index % 3, 3, PI));
        renderer.play_animation(model, *anim, *anim != AnimationId::DEATH);
        model
    })
    .collect();

    // One who runs across the back of the room, and one who walks in behind the party.
    let runner = renderer.spawn(
        &hero("druid"),
        "Runner",
        place(-3.0 * ROW_YARDS, 3, 2, PI / 2.0),
    );
    renderer.play_animation(runner, AnimationId::RUN, true);
    renderer.set_pose(
        runner,
        Pose {
            pos: [MIDDLE[0] - 3.0 * ROW_YARDS, MIDDLE[1] + 12.0, MIDDLE[2]],
            yaw: PI / 2.0,
        },
        BOLT_SECS,
    );
    let walker = renderer.spawn(
        &hero("shaman"),
        "Walker",
        place(-3.0 * ROW_YARDS, 0, 2, 0.0),
    );
    renderer.play_animation(walker, AnimationId::WALK, true);

    // Two rings on the tank to tell apart, and one on an enemy.
    let (tank, target) = (party[0], enemies[0]);
    let mut auras = vec![
        renderer.attach_aura_visual(tank, &SpellVisualRef(FROST.to_owned())),
        renderer.attach_aura_visual(tank, &SpellVisualRef(FIREBALL.to_owned())),
        renderer.attach_aura_visual(target, &SpellVisualRef(SHADOW.to_owned())),
    ];
    let stopped = renderer.attach_aura_visual(tank, &SpellVisualRef(SHADOW.to_owned()));
    renderer.stop_fx(stopped);
    auras.retain(|aura| *aura != stopped);

    // Bolts both ways, part of the way there by the time of the shot.
    let bolt = |renderer: &mut dyn Renderer, from: ModelHandle, to: ModelHandle, fx: &str| {
        let (start, end) = (
            renderer.anchor(from, Socket::HandR),
            renderer.anchor(to, Socket::Chest),
        );
        renderer.spawn_spell_visual(&SpellVisualRef(fx.to_owned()), start, end, BOLT_SECS)
    };
    let bolts = vec![
        bolt(renderer, party[3], enemies[1], FIREBALL),
        bolt(renderer, party[4], enemies[4], FROST),
        bolt(renderer, enemies[1], party[0], SHADOW),
    ];
    let stopped = bolt(renderer, party[2], enemies[2], FROST);
    renderer.stop_fx(stopped);

    // A cast held at a target and let go (tasks 4.8.2, 5.4.4), so nothing of it is left in the shot.
    let hold = renderer.cast_visual(
        party[3],
        &SpellVisualRef(FIREBALL.to_owned()),
        CastPart::Hold,
        &[enemies[1]],
    );
    renderer.stop_fx(hold);

    // One who is hidden, and one who leaves.
    let hidden = renderer.spawn(&hero("paladin"), "Hidden", place(0.0, 0, 1, 0.0));
    renderer.set_visible(hidden, false);
    // In front of the world, as the Guild Hall's party is (`[PRES-122]`); the stub draws no world in
    // front of a capsule, so the shot is the same.
    renderer.set_in_front(tank, true);
    // Into the studio and out again (`[PRES-125]`), so the shot is still the world camera's.
    renderer.set_studio(
        tank,
        Some(CameraPose {
            pos: [-5.0, 0.0, 1.0],
            look_at: [0.0, 0.0, 1.0],
            fov_deg: 40.0,
            pull_in: false,
        }),
    );
    renderer.set_studio(tank, None);
    // A name handed over and taken back (`[PRES-127]`); the stub draws no names, so the shot is the same.
    renderer.set_name(
        tank,
        Some(&UnitName {
            lines: vec!["Tank".to_owned()],
            tone: NameTone::Party,
        }),
    );
    renderer.set_name(tank, None);
    // A combat text handed over (`[PRES-041]`); the stub draws none, so the shot is the same.
    renderer.float_text(
        tank,
        &FloatText {
            words: "123".to_owned(),
            style: FloatStyle::Number,
            rgb: [255, 255, 255],
        },
    );
    let gone = renderer.spawn(&hero("warlock"), "Gone", place(0.0, 0, 1, 0.0));
    renderer.attach_aura_visual(gone, &SpellVisualRef(FROST.to_owned()));
    renderer.despawn(gone);

    let _ = renderer.anchor(tank, Socket::Head);
    let _ = renderer.anchor(tank, Socket::Feet);
    let _ = renderer.icon(&IconRef("INV_Sword_04".to_owned()));
    let _ = renderer.class_portrait("class:mage", "race:human");
    let _ = renderer.poll_events();
    let _ = renderer.diagnostics();

    Staged {
        interior,
        party,
        enemies,
        bolts,
        auras,
    }
}
