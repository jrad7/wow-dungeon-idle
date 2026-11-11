//! The ability flash (spec 10 §3.6, `[PRES-046]`, issue #5): when a party unit starts a cast or uses an
//! instant, its ability's icon pops in over the centre of its body, then fades.
//!
//! [`AbilityFlash`] is the model, with no drawing, built as [`super::floating`]'s is: at most one
//! [`Flash`] per party unit, the one of its latest `CastStarted` or `AbilityUsed`, so a unit's next use
//! replaces its icon at once. The icon is the ability's `AbilityDef.icon` from content.
//!
//! **How it shows.** A flash pops in at [`theme::FLASH_POP`] times its size and eases down to it over
//! [`FLASH_POP_SECS`], like a crit's punch, at full strength. It then holds for [`FLASH_HOLD_SECS`]
//! (counted from its start, so the pop is inside it) and fades over [`FLASH_FADE_SECS`]. A cast's icon
//! pops in at `CastStarted` and holds while the cast runs; its `AbilityUsed` or `CastInterrupted` starts
//! the hold-and-fade clock again, without a second pop. All in game time.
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
use idle_render::{Renderer, Socket};
use idle_sim::EventKind;
use idle_sim::state::Team;

use crate::scene::combat::FightScene;
use crate::ui::theme;

/// How long the pop takes to ease down to the icon's size, in game time.
pub const FLASH_POP_SECS: f32 = 0.15;
/// How long a flash holds at full strength from its start (or a cast's end), the pop included.
pub const FLASH_HOLD_SECS: f32 = 0.35;
/// How long it then takes to fade. Hold and fade together are under the fastest gap between a hero's
/// actions (about 1 s at the ATB's top speed); a quicker next use replaces it anyway.
pub const FLASH_FADE_SECS: f32 = 0.45;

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
    /// Game time since it first had a point, for the pop.
    pub age: f32,
    /// Game time since it started, or since its cast ended, for the hold and the fade.
    pub since_resolve: f32,
    /// Which flash this is, in the order they came, so a node knows when its unit has a new one.
    pub serial: u64,
}

impl Flash {
    /// How opaque it is: whole while casting and through the hold, then to nothing over the fade.
    pub fn alpha(&self) -> f32 {
        if self.casting || self.since_resolve < FLASH_HOLD_SECS {
            return 1.0;
        }
        let fade = (self.since_resolve - FLASH_HOLD_SECS) / FLASH_FADE_SECS;
        1.0 - fade.clamp(0.0, 1.0)
    }

    /// Its size as a multiple of [`theme::ICON_FLASH`]: [`theme::FLASH_POP`] when it appears, easing out
    /// (`1 - (1 - t)²`) to 1 over [`FLASH_POP_SECS`].
    pub fn scale(&self) -> f32 {
        let t = (self.age / FLASH_POP_SECS).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t) * (1.0 - t);
        theme::FLASH_POP + (1.0 - theme::FLASH_POP) * eased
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
                age: 0.0,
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
            if flash.point.is_some() {
                flash.age += dt;
                if !flash.casting {
                    flash.since_resolve += dt;
                }
            }
            !flash.gone()
        });
    }

    pub fn clear(&mut self) {
        self.flashes.clear();
        self.party.clear();
    }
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
        }
    }

    /// Units 1 and 2 the party's, 7 an enemy.
    fn fight() -> EventKind {
        EventKind::CombatStarted {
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
        flash.advance(1.0);
        assert!(only(&flash).age.abs() < f32::EPSILON, "no point, no age");
        place(&mut flash);
        flash.advance(FLASH_HOLD_SECS * 0.9);
        assert!((only(&flash).alpha() - 1.0).abs() < f32::EPSILON);
        flash.advance(FLASH_HOLD_SECS * 0.1 + FLASH_FADE_SECS * 0.5);
        let alpha = only(&flash).alpha();
        assert!(alpha > 0.0 && alpha < 1.0, "{alpha}");
        flash.advance(FLASH_FADE_SECS * 0.5 + 0.01);
        assert_eq!(flash.flashes().count(), 0, "gone after hold and fade");
    }

    // [PRES-046] It pops in like a crit: `FLASH_POP` times its size at first, falling to its size over
    // `FLASH_POP_SECS`, at full strength throughout.
    #[test]
    fn it_pops_in_like_a_crit() {
        let mut flash = flashing(&[used(1, STRIKE)]);
        place(&mut flash);
        assert!((only(&flash).scale() - theme::FLASH_POP).abs() < f32::EPSILON);
        let mut last = only(&flash).scale();
        for _ in 0..10 {
            flash.advance(FLASH_POP_SECS / 10.0);
            let one = only(&flash);
            assert!(one.scale() < last, "{} then {}", last, one.scale());
            assert!((one.alpha() - 1.0).abs() < f32::EPSILON);
            last = one.scale();
        }
        assert!((last - 1.0).abs() < 1e-4, "{last}");
        flash.advance(0.05);
        assert!((only(&flash).scale() - 1.0).abs() < f32::EPSILON);
    }

    // [PRES-046] A cast's icon holds at full strength as long as the cast runs; its `AbilityUsed` starts
    // the fade, without a second pop.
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
        assert!((one.scale() - 1.0).abs() < f32::EPSILON, "no second pop");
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

    // [PRES-046] A unit's next use replaces its icon at once: one flash, the new one's, popping again.
    #[test]
    fn the_next_use_replaces_the_last() {
        let mut flash = flashing(&[used(1, STRIKE)]);
        place(&mut flash);
        flash.advance(FLASH_POP_SECS * 2.0);
        let first = only(&flash).serial;
        flash.on_event(&cast(1, FIREBALL), db(), false);
        let one = only(&flash);
        assert_eq!(one.icon, icon_of(FIREBALL));
        assert!(one.serial > first);
        assert!((one.scale() - theme::FLASH_POP).abs() < f32::EPSILON);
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
}
