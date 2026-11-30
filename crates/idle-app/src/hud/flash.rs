//! The ability flash (spec 10 §3.6, `[PRES-046]`, issue #5): when a party unit starts a cast or uses an
//! instant, its ability's icon shows over the centre of its body, then slides down as it fades.
//!
//! [`AbilityFlash`] is the model, with no drawing, built as [`super::floating`]'s is: at most one
//! [`Flash`] per party unit, the one of its latest `CastStarted` or `AbilityUsed`, so a unit's next use
//! replaces its icon at once. The icon is the ability's `AbilityDef.icon` from content.
//!
//! **How it shows.** A flash appears at [`theme::ICON_FLASH`], solid and still, and holds for
//! [`FLASH_HOLD_SECS`]. It then fades over [`FLASH_FADE_SECS`] while sliding [`theme::FLASH_SLIDE`] down
//! the screen. A cast's icon appears at `CastStarted` and stays solid and still while the cast runs; its
//! `AbilityUsed` or `CastInterrupted` starts the hold-and-fade clock. All in game time.
//!
//! **One node per hero.** Each party unit draws in its own node of the pool, by its place in the party
//! ([`AbilityFlash::slot_of`]), for the whole fight, so a party-mate's flash coming or going never moves
//! an icon to another node (which would hide it while the new node loads its picture: a blink).
//!
//! **Where.** The unit's `Chest` socket, its body's middle, read **every frame**, so the icon stays on a
//! hero who moves during a cast. [`anchor_flash`] runs ahead of `scene::play_scene`, as
//! [`super::floating::anchor_floating`] does, so the stub and wenilla read the same pose (see
//! `hud::floating`'s "When the head is read"). Nothing is read while the fight is staging; a unit out of
//! view drops its flash; a flash ages only once it has a point.
//!
//! Party units only, basic attacks included (issue #5, D1 (a), D2 (a)). Catch-up's last stage and a skip
//! show none and clear what is up.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::id::AbilityId;
use idle_render::{IconRef, Renderer, Socket};
use idle_sim::EventKind;
use idle_sim::state::Team;

use crate::player::Dispatch;
use crate::player::pacing::factor;
use crate::render::ActiveRenderer;
use crate::scene::CurrentFight;
use crate::scene::combat::FightScene;
use crate::session::{Content, Session};
use crate::states::AppState;
use crate::ui::{Portrait, PortraitSource, empty_portrait, theme};

/// How long a flash holds at full strength from its start (or a cast's end), in game time.
pub const FLASH_HOLD_SECS: f32 = 1.05;
/// How long it then takes to fade and slide down. Hold and fade together (2.4 s) are under the ~3 s a
/// hero takes between actions at base ATB; a quicker next use replaces it (`[PRES-046]`).
pub const FLASH_FADE_SECS: f32 = 1.35;

/// One unit's icon.
#[derive(Clone, Debug, PartialEq)]
pub struct Flash {
    pub unit: u32,
    pub ability: String,
    /// The ability's `AbilityDef.icon`.
    pub icon: String,
    /// A cast still running: it holds at full strength.
    pub casting: bool,
    /// The unit's `Chest`, in the port's yards, as of the last read.
    pub point: Option<[f32; 3]>,
    /// Game time since it started, or since its cast ended, for the hold and the fade.
    pub since_resolve: f32,
    /// Which flash this is, in the order they came, so a node knows when its unit has a new one.
    pub serial: u64,
}

impl Flash {
    /// How opaque it is: whole while casting and through the hold, then to nothing over the fade.
    pub fn alpha(&self) -> f32 {
        1.0 - self.fade()
    }

    /// How far down it has slid, in UI px: none while casting and through the hold, then down to
    /// [`theme::FLASH_SLIDE`] over the fade.
    pub fn drop_px(&self) -> f32 {
        theme::FLASH_SLIDE * self.fade()
    }

    /// The fade's progress, 0 to 1 (linear): 0 while casting and through the hold.
    fn fade(&self) -> f32 {
        if self.casting || self.since_resolve < FLASH_HOLD_SECS {
            return 0.0;
        }
        ((self.since_resolve - FLASH_HOLD_SECS) / FLASH_FADE_SECS).clamp(0.0, 1.0)
    }

    /// Faded out, with no cast holding it.
    fn gone(&self) -> bool {
        !self.casting && self.since_resolve >= FLASH_HOLD_SECS + FLASH_FADE_SECS
    }
}

/// The party's flashes, one per unit at most.
#[derive(Resource, Debug, Default)]
pub struct AbilityFlash {
    /// This fight's party units.
    party: BTreeSet<u32>,
    flashes: BTreeMap<u32, Flash>,
    serial: u64,
}

impl AbilityFlash {
    /// The flashes there are, in unit order.
    pub fn flashes(&self) -> impl Iterator<Item = &Flash> {
        self.flashes.values()
    }

    /// The pool node a unit draws in: its place in this fight's party, fixed for the fight. `None` for
    /// a unit that is not the party's, or past [`FLASH_POOL`].
    pub fn slot_of(&self, unit: u32) -> Option<usize> {
        self.party
            .iter()
            .position(|&one| one == unit)
            .filter(|&slot| slot < FLASH_POOL)
    }

    /// An event dispatch let out. `cut` is catch-up's last stage or a skip: it shows nothing and takes
    /// down what is up, so a skip leaves no icon behind.
    pub fn on_event(&mut self, kind: &EventKind, content: &ContentDb, cut: bool) {
        match kind {
            // Unit ids start again with each fight.
            EventKind::CombatStarted { units, .. } => {
                self.flashes.clear();
                self.party = units
                    .iter()
                    .filter(|spawn| spawn.team == Team::Party)
                    .map(|spawn| spawn.unit.0)
                    .collect();
                return;
            }
            EventKind::UnitDied { unit, .. } | EventKind::UnitFled { unit } => {
                self.flashes.remove(&unit.0);
                return;
            }
            EventKind::CastInterrupted { unit } => {
                if let Some(flash) = self.flashes.get_mut(&unit.0)
                    && flash.casting
                {
                    flash.casting = false;
                    flash.since_resolve = 0.0;
                }
                return;
            }
            _ => {}
        }
        let (unit, ability, casting) = match kind {
            EventKind::CastStarted { unit, ability, .. } => (unit.0, ability, true),
            EventKind::AbilityUsed { unit, ability, .. } => (unit.0, ability, false),
            _ => return,
        };
        if !self.party.contains(&unit) {
            return;
        }
        if cut {
            self.flashes.clear();
            return;
        }
        // A cast resolving: its icon stays, and the fade starts now.
        if !casting
            && let Some(flash) = self.flashes.get_mut(&unit)
            && flash.casting
            && flash.ability == *ability
        {
            flash.casting = false;
            flash.since_resolve = 0.0;
            return;
        }
        let icon = AbilityId::new(ability)
            .ok()
            .and_then(|id| content.by_id(&id))
            .map(|def| def.icon.clone())
            .filter(|icon| !icon.is_empty());
        // The latest use is the one shown; one with no icon shows nothing, not the last one's.
        let Some(icon) = icon else {
            self.flashes.remove(&unit);
            return;
        };
        self.serial += 1;
        self.flashes.insert(
            unit,
            Flash {
                unit,
                ability: ability.clone(),
                icon,
                casting,
                point: None,
                since_resolve: 0.0,
                serial: self.serial,
            },
        );
    }

    /// Reads each flash's `Chest`, every frame. Before the frame's events reach the scene, so every answer
    /// is as of the last frame.
    pub fn anchor(&mut self, fight: &FightScene, renderer: &dyn Renderer) {
        if fight.staging() {
            return;
        }
        self.flashes
            .retain(|_, flash| match fight.model_of(flash.unit) {
                Some(model) => {
                    flash.point = Some(renderer.anchor(model, Socket::Chest));
                    true
                }
                None => false,
            });
    }

    /// A frame's game time: each flash with a point ages, and one faded out goes.
    pub fn advance(&mut self, dt_secs: f32) {
        let dt = if dt_secs.is_finite() {
            dt_secs.max(0.0)
        } else {
            0.0
        };
        self.flashes.retain(|_, flash| {
            if flash.point.is_some() && !flash.casting {
                flash.since_resolve += dt;
            }
            !flash.gone()
        });
    }

    pub fn clear(&mut self) {
        self.flashes.clear();
        self.party.clear();
    }
}

/// Icons on screen at once: one per party unit, and a party is always 5 (spec 06).
pub const FLASH_POOL: usize = 5;

/// One node of the pool: it draws the `slot`-th party unit's flash ([`AbilityFlash::slot_of`]), and
/// `serial` is the flash it last showed (0 is none yet).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlashSlot {
    pub slot: usize,
    pub serial: u64,
}

/// The pool's nodes, with the run (`[PRES-100]`): hidden icons, placed over the scene, that ask the
/// renderer for nothing until a flash gives them a picture.
pub(crate) fn spawn_flash(mut commands: Commands, mut flash: ResMut<AbilityFlash>) {
    flash.clear();
    for slot in 0..FLASH_POOL {
        commands
            .spawn((
                DespawnOnExit(AppState::Run),
                FlashSlot { slot, serial: 0 },
                empty_portrait(theme::ICON_FLASH),
                Visibility::Hidden,
                GlobalZIndex(theme::Z_FLASH),
                Pickable::IGNORE,
            ))
            .insert(Node {
                position_type: PositionType::Absolute,
                width: px(theme::ICON_FLASH),
                height: px(theme::ICON_FLASH),
                ..default()
            });
    }
}

/// Each flash's `Chest`, every frame. Ahead of `scene::play_scene`.
pub(crate) fn anchor_flash(
    fight: Res<CurrentFight>,
    renderer: Res<ActiveRenderer>,
    mut flash: ResMut<AbilityFlash>,
) {
    flash.anchor(&fight.0, renderer.0.as_ref());
}

/// What dispatch let out this frame, then the frame's game time. After `scene::play_scene`.
pub(crate) fn take_flash(
    time: Res<Time<Real>>,
    session: Res<Session>,
    dispatch: Res<Dispatch>,
    content: Option<Res<Content>>,
    mut flash: ResMut<AbilityFlash>,
) {
    if let Some(content) = content {
        let cut = dispatch.cut_animations;
        for event in dispatch.released() {
            flash.on_event(&event.kind, &content.0, cut);
        }
    }
    flash.advance(time.delta_secs() * factor(session.speed()) as f32);
}

/// Each node centred on its unit's body through the engine's camera, slid down and faded as far as the
/// fade has got. A node waits hidden until its picture is ready, so it never shows a dark slot or the last
/// flash's icon. With no window there is no viewport, so every node stays hidden, as floating text does.
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn draw_flash(
    flash: Res<AbilityFlash>,
    renderer: Res<ActiveRenderer>,
    ui_scale: Res<UiScale>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut nodes: Query<(
        &mut FlashSlot,
        &mut Portrait,
        &mut Node,
        &mut ImageNode,
        &mut Visibility,
    )>,
) {
    let camera = cameras.iter().find(|(camera, _)| camera.is_active);
    for (mut slot, mut portrait, mut layout, mut image, mut shown) in &mut nodes {
        let one = flash
            .flashes()
            .find(|one| flash.slot_of(one.unit) == Some(slot.slot));
        let at = one.and_then(|one| {
            let point = Vec3::from_array(renderer.0.scene_point(one.point?));
            let (camera, transform) = camera?;
            camera.world_to_viewport(transform, point).ok()
        });
        let (Some(one), Some(at)) = (one, at) else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        if slot.serial != one.serial {
            slot.serial = one.serial;
            portrait.set_source(PortraitSource::Icon(IconRef(one.icon.clone())));
        }
        if !portrait.ready() {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        }
        let scale = ui_scale.0.max(f32::EPSILON);
        let size = theme::ICON_FLASH;
        // Centred on the body's middle; screen y grows downward, so the fade's slide adds to it.
        let left = px(at.x / scale - size / 2.0);
        let top = px(at.y / scale - size / 2.0 + one.drop_px());
        if layout.left != left {
            layout.left = left;
        }
        if layout.top != top {
            layout.top = top;
        }
        let colour = image.color.with_alpha(one.alpha());
        if image.color != colour {
            image.color = colour;
        }
        shown.set_if_neq(Visibility::Inherited);
    }
}

/// `AppState::Run` ended.
pub(crate) fn forget_flash(mut flash: ResMut<AbilityFlash>) {
    flash.clear();
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, OnceLock};

    use idle_content::common::Resource;
    use idle_content::run::{HeldWeapons, Row};
    use idle_sim::events::{UnitSpawn, UnitVisual};
    use idle_sim::state::{Tick, UnitId};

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

    fn icon_of(ability: &str) -> String {
        let id = AbilityId::new(ability).expect("an id");
        db().by_id(&id).expect("the ability").icon.clone()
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

    /// Units 1 and 2 the party's, 7 an enemy.
    fn fight() -> EventKind {
        EventKind::CombatStarted {
            prepare: false,
            pack: "pack:x".to_owned(),
            units: vec![
                spawn(1, Team::Party),
                spawn(2, Team::Party),
                spawn(7, Team::Enemy),
            ],
        }
    }

    fn used(unit: u32, ability: &str) -> EventKind {
        EventKind::AbilityUsed {
            unit: UnitId(unit),
            ability: ability.to_owned(),
            targets: vec![UnitId(7)],
        }
    }

    fn cast(unit: u32, ability: &str) -> EventKind {
        EventKind::CastStarted {
            unit: UnitId(unit),
            ability: ability.to_owned(),
            targets: vec![UnitId(7)],
            ends_at: Tick(30),
        }
    }

    fn flashing(events: &[EventKind]) -> AbilityFlash {
        let mut flash = AbilityFlash::default();
        flash.on_event(&fight(), db(), false);
        for event in events {
            flash.on_event(event, db(), false);
        }
        flash
    }

    /// As `anchor` would: every flash has a point.
    fn place(flash: &mut AbilityFlash) {
        for one in flash.flashes.values_mut() {
            one.point = Some([0.0; 3]);
        }
    }

    fn only(flash: &AbilityFlash) -> &Flash {
        let mut all = flash.flashes();
        let one = all.next().expect("a flash");
        assert!(all.next().is_none(), "one flash");
        one
    }

    // [PRES-046] An instant shows its own ability's icon, whole through the hold, then fades and goes.
    #[test]
    fn an_instant_flashes_its_own_icon_then_fades() {
        let mut flash = flashing(&[used(1, STRIKE)]);
        let one = only(&flash);
        assert_eq!(one.icon, icon_of(STRIKE));
        assert!(!one.icon.is_empty());
        flash.advance(FLASH_HOLD_SECS + FLASH_FADE_SECS + 1.0);
        assert!(
            only(&flash).since_resolve.abs() < f32::EPSILON,
            "no point, no age"
        );
        place(&mut flash);
        flash.advance(FLASH_HOLD_SECS * 0.9);
        assert!((only(&flash).alpha() - 1.0).abs() < f32::EPSILON);
        flash.advance(FLASH_HOLD_SECS * 0.1 + FLASH_FADE_SECS * 0.5);
        let alpha = only(&flash).alpha();
        assert!(alpha > 0.0 && alpha < 1.0, "{alpha}");
        flash.advance(FLASH_FADE_SECS * 0.5 + 0.01);
        assert_eq!(flash.flashes().count(), 0, "gone after hold and fade");
    }

    // [PRES-046] Issue #5 round 3: no pop; it stays still through the hold, then slides down to
    // `FLASH_SLIDE` while it fades. A cast's icon stays still and solid however long the cast runs.
    #[test]
    fn it_slides_down_as_it_fades() {
        let mut flash = flashing(&[used(1, STRIKE)]);
        place(&mut flash);
        for _ in 0..10 {
            assert!(only(&flash).drop_px().abs() < f32::EPSILON);
            assert!((only(&flash).alpha() - 1.0).abs() < f32::EPSILON);
            flash.advance(FLASH_HOLD_SECS / 10.0 * 0.99);
        }
        flash.advance(FLASH_HOLD_SECS * 0.011);
        let (mut drop, mut alpha) = (only(&flash).drop_px(), only(&flash).alpha());
        for _ in 0..9 {
            flash.advance(FLASH_FADE_SECS / 10.0);
            let one = only(&flash);
            assert!(one.drop_px() > drop, "{drop} then {}", one.drop_px());
            assert!(one.alpha() < alpha, "{alpha} then {}", one.alpha());
            (drop, alpha) = (one.drop_px(), one.alpha());
        }
        let one = flash.flashes.values_mut().next().expect("a flash");
        one.since_resolve = FLASH_HOLD_SECS + FLASH_FADE_SECS;
        assert!((one.drop_px() - theme::FLASH_SLIDE).abs() < 1e-4);
        assert!(one.alpha().abs() < 1e-6);

        let mut flash = flashing(&[cast(2, FIREBALL)]);
        place(&mut flash);
        for _ in 0..20 {
            flash.advance(1.0);
        }
        let one = only(&flash);
        assert!(one.drop_px().abs() < f32::EPSILON);
        assert!((one.alpha() - 1.0).abs() < f32::EPSILON);
    }

    // [PRES-046] Issue #5 round 3: a party unit keeps its node for the fight, whoever else flashes, so a
    // cast's icon never moves node (and blinks) when a party-mate acts.
    #[test]
    fn a_unit_keeps_its_slot() {
        let mut flash = flashing(&[cast(2, FIREBALL)]);
        place(&mut flash);
        assert_eq!(flash.slot_of(2), Some(1));
        flash.on_event(&used(1, STRIKE), db(), false);
        place(&mut flash);
        assert_eq!(flash.slot_of(1), Some(0));
        assert_eq!(flash.slot_of(2), Some(1));
        for _ in 0..30 {
            flash.advance((FLASH_HOLD_SECS + FLASH_FADE_SECS) / 20.0);
            assert_eq!(flash.slot_of(2), Some(1));
        }
        let units: Vec<u32> = flash.flashes().map(|one| one.unit).collect();
        assert_eq!(units, vec![2], "unit 1's faded, unit 2's cast holds");
        assert_eq!(flash.slot_of(2), Some(1));
        assert_eq!(flash.slot_of(7), None, "an enemy has no node");
    }

    // [PRES-046] A cast's icon holds at full strength as long as the cast runs; its `AbilityUsed` starts
    // the fade.
    #[test]
    fn a_cast_holds_until_it_resolves() {
        let mut flash = flashing(&[cast(1, FIREBALL)]);
        place(&mut flash);
        let serial = only(&flash).serial;
        assert_eq!(only(&flash).icon, icon_of(FIREBALL));
        for _ in 0..10 {
            flash.advance(1.0);
        }
        assert!((only(&flash).alpha() - 1.0).abs() < f32::EPSILON);
        flash.on_event(&used(1, FIREBALL), db(), false);
        let one = only(&flash);
        assert_eq!(one.serial, serial, "the same flash, not a new one");
        assert!(!one.casting);
        flash.advance(FLASH_HOLD_SECS * 0.5);
        assert!((only(&flash).alpha() - 1.0).abs() < f32::EPSILON, "holds");
        flash.advance(FLASH_HOLD_SECS * 0.5 + FLASH_FADE_SECS + 0.01);
        assert_eq!(flash.flashes().count(), 0);
    }

    // [PRES-046] An interrupted cast's icon fades as a resolved one's does.
    #[test]
    fn an_interrupt_fades_the_cast() {
        let mut flash = flashing(&[cast(1, FIREBALL)]);
        place(&mut flash);
        flash.advance(5.0);
        flash.on_event(&EventKind::CastInterrupted { unit: UnitId(1) }, db(), false);
        assert!(!only(&flash).casting);
        flash.advance(FLASH_HOLD_SECS + FLASH_FADE_SECS + 0.01);
        assert_eq!(flash.flashes().count(), 0);
    }

    // [PRES-046] A unit's next use replaces its icon at once: one flash, the new one's.
    #[test]
    fn the_next_use_replaces_the_last() {
        let mut flash = flashing(&[used(1, STRIKE)]);
        place(&mut flash);
        flash.advance(FLASH_HOLD_SECS * 0.5);
        let first = only(&flash).serial;
        flash.on_event(&cast(1, FIREBALL), db(), false);
        let one = only(&flash);
        assert_eq!(one.icon, icon_of(FIREBALL));
        assert!(one.serial > first);
        assert!(one.since_resolve.abs() < f32::EPSILON, "a fresh clock");
        // Another unit's use is its own flash.
        flash.on_event(&used(2, STRIKE), db(), false);
        let units: Vec<u32> = flash.flashes().map(|one| one.unit).collect();
        assert_eq!(units, vec![1, 2]);
    }

    // [PRES-046] Issue #5, D1 (a): enemies show none.
    #[test]
    fn enemies_do_not_flash() {
        let flash = flashing(&[used(7, STRIKE), cast(7, FIREBALL)]);
        assert_eq!(flash.flashes().count(), 0);
    }

    // [PRES-046] Catch-up's last stage and a skip show none, and take down what was up.
    #[test]
    fn cut_shows_nothing_and_clears() {
        let mut flash = flashing(&[used(1, STRIKE), cast(2, FIREBALL)]);
        assert_eq!(flash.flashes().count(), 2);
        flash.on_event(&used(1, STRIKE), db(), true);
        assert_eq!(flash.flashes().count(), 0);
        flash.on_event(&cast(2, FIREBALL), db(), true);
        assert_eq!(flash.flashes().count(), 0);
    }

    // [PRES-046] A new fight starts clear, with its own party; a unit that dies or flees loses its icon.
    #[test]
    fn a_new_fight_clears() {
        let mut flash = flashing(&[used(1, STRIKE), used(2, STRIKE)]);
        flash.on_event(
            &EventKind::UnitDied {
                unit: UnitId(2),
                killer: None,
            },
            db(),
            false,
        );
        assert_eq!(only(&flash).unit, 1);
        flash.on_event(
            &EventKind::CombatStarted {
                prepare: false,
                pack: "pack:y".to_owned(),
                units: vec![spawn(7, Team::Party)],
            },
            db(),
            false,
        );
        assert_eq!(flash.flashes().count(), 0);
        flash.on_event(&used(1, STRIKE), db(), false);
        assert_eq!(
            flash.flashes().count(),
            0,
            "unit 1 is not this fight's party"
        );
        flash.on_event(&used(7, STRIKE), db(), false);
        assert_eq!(only(&flash).unit, 7);
    }

    /// A whole run in the real app, watched frame by frame.
    mod in_the_app {
        use std::path::Path;
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;
        use idle_sim::Command;
        use idle_sim::state::Speed;

        use super::super::*;
        use crate::player::Dispatch;
        use crate::screens::Intent;
        use crate::session::Session;
        use crate::states::{AppState, RunState};
        use crate::{AppConfig, build};

        /// What the watch saw, over the run.
        #[derive(Resource, Default)]
        struct Watch {
            /// This fight's party, and each unit's latest `CastStarted` or `AbilityUsed` let out.
            party: BTreeSet<u32>,
            latest: BTreeMap<u32, String>,
            newest: u64,
            made: u64,
            /// Each flash seen so far and the node it first drew in.
            slots: BTreeMap<u64, Option<usize>>,
            by_enemies: u64,
            cut_frames: u64,
            pools: Vec<usize>,
            problems: Vec<String>,
        }

        /// Right after the frame's flashes are taken: at most one per unit, a party unit's, showing its
        /// latest use; none after a cut.
        fn flashes_taken(
            dispatch: Res<Dispatch>,
            flash: Res<AbilityFlash>,
            mut watch: ResMut<Watch>,
        ) {
            for event in dispatch.released() {
                match &event.kind {
                    EventKind::CombatStarted { units, .. } => {
                        watch.latest.clear();
                        watch.party = units
                            .iter()
                            .filter(|spawn| spawn.team == Team::Party)
                            .map(|spawn| spawn.unit.0)
                            .collect();
                    }
                    EventKind::CastStarted { unit, ability, .. }
                    | EventKind::AbilityUsed { unit, ability, .. } => {
                        if !watch.party.contains(&unit.0) {
                            watch.by_enemies += 1;
                        }
                        watch.latest.insert(unit.0, ability.clone());
                    }
                    _ => {}
                }
            }
            if dispatch.cut_animations {
                watch.cut_frames += 1;
                if flash.flashes().next().is_some() {
                    watch.problems.push("a flash after a cut".to_owned());
                }
            }
            let mut units = BTreeSet::new();
            for one in flash.flashes() {
                if !units.insert(one.unit) {
                    watch.problems.push(format!("unit {} has two", one.unit));
                }
                if !watch.party.contains(&one.unit) {
                    watch
                        .problems
                        .push(format!("unit {} is no party unit", one.unit));
                }
                let latest = watch.latest.get(&one.unit).cloned();
                if latest.as_ref() != Some(&one.ability) {
                    watch.problems.push(format!(
                        "unit {} shows {} after {latest:?}",
                        one.unit, one.ability
                    ));
                }
                if one.serial > watch.newest {
                    watch.made += 1;
                }
                let slot = flash.slot_of(one.unit);
                let first = *watch.slots.entry(one.serial).or_insert(slot);
                if first != slot {
                    watch.problems.push(format!(
                        "flash {} moved from node {first:?} to {slot:?}",
                        one.serial
                    ));
                }
            }
            watch.newest = flash
                .flashes()
                .map(|one| one.serial)
                .max()
                .unwrap_or(0)
                .max(watch.newest);
        }

        fn pool_size(
            state: Option<Res<State<AppState>>>,
            nodes: Query<&FlashSlot>,
            mut watch: ResMut<Watch>,
        ) {
            if state.is_some_and(|state| *state.get() == AppState::Run) {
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

        // [PRES-046] [PRES-100] A whole Ragefire Chasm run at 2× on the stub, watched every frame: each
        // party unit has at most one flash, the ability of its latest `CastStarted` or `AbilityUsed` let
        // out so far; no enemy ever has one; a cut leaves none; and the pool of nodes is the same size
        // from the run's start to its end.
        #[test]
        fn a_whole_run_flashes_each_heros_latest_ability() {
            let mut app = build(AppConfig {
                headless: true,
                content: Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base")),
                seed: Some(1),
                ..AppConfig::default()
            });
            app.init_resource::<Watch>()
                .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                    50,
                )))
                .add_systems(Update, flashes_taken.after(take_flash).before(draw_flash))
                .add_systems(Last, pool_size);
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
                        "name": "Flasher", "race": "race:undead", "class": "class:priest",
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
            eprintln!(
                "{} flashes made, {} enemy uses not flashed, {} cut frames, pool {:?}",
                watch.made, watch.by_enemies, watch.cut_frames, watch.pools
            );
            assert!(
                watch.problems.is_empty(),
                "{} problems, first {:?}",
                watch.problems.len(),
                watch.problems.first()
            );
            assert_eq!(watch.pools, vec![FLASH_POOL], "the pool never changes size");
            assert!(watch.made > 100, "{} flashes", watch.made);
            assert!(watch.by_enemies > 0, "enemies acted");
        }
    }
}
