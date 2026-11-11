//! What the unit frames say, from the fight as of the tick on screen, with no Bevy (spec 10 §3.6,
//! `[PRES-040]`, ADR-0034).
//!
//! Every number is the view's: [`Frames::shown`](crate::player::frames::Frames::shown) is
//! `snapshot().combat` for the presented tick, so a frame needs no event to stand up, and a save loaded
//! into a fight draws from its first view. Three things move between ticks or need a tick the view does
//! not keep, and each has one rule here:
//!
//! - **ATB** is linear between the two values it knows, the tick on screen's and the next tick's,
//!   which the player already holds as the sim leads the screen, by the fraction of the tick the screen
//!   has played. With no next value yet, or a lower one (the reset), it stands, and `AtbFilled` snaps it
//!   full, so no line runs across a reset and none guesses past what the sim said (`[PRES-040]`).
//! - **A cast's bar** runs from `ends_at` less the ability's `cast_ticks` to `ends_at`. The view keeps
//!   no start (spec 10's change log, task 4.0.2), and a rule from the tick a cast was first seen would
//!   draw a save loaded mid-cast differently from the game that made it. Under a `cast_time_mod` the
//!   bar starts part filled, or waits empty a tick or two, and still fills as the cast resolves.
//! - **An aura's sweep** is `until` less the tick, over the aura's `duration_ticks`. While its holder is
//!   down the sweep stands still, from the first tick the model saw it `Dead` or `Fled` (ADR-0034); a
//!   spawn with `hp: 0` is down from the start.

use std::collections::BTreeMap;

use idle_content::ContentDb;
use idle_content::abilities::AuraKind;
use idle_content::common::Resource;
use idle_content::id::{AbilityId, AuraId};
use idle_sim::events::UnitVisual;
use idle_sim::snapshot::{CombatUnitView, CombatView, MemberVitalsView, UnitStatus};
use idle_sim::state::{Team, UnitId};

/// One unit's frame.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitFrame {
    pub unit: UnitId,
    pub team: Team,
    pub name: String,
    pub level: u8,
    /// A hero's class content id, for its colour; `None` for a creature.
    pub class: Option<String>,
    pub status: UnitStatus,
    pub hp: u32,
    pub hp_max: u32,
    pub resource: Option<Resource>,
    pub resource_now: u32,
    pub resource_max: u32,
    /// The view's bar value, out of `atb_full`.
    pub atb: u32,
    pub atb_full: u32,
    /// What the ATB bar shows, as a fraction: `atb` at the tick, or on its way to the next.
    pub atb_shown: f32,
    pub cast: Option<CastFrame>,
    /// Shown auras, in the view's order; hidden ones are left out.
    pub auras: Vec<AuraFrame>,
}

/// A cast in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct CastFrame {
    pub ability: String,
    pub name: String,
    pub icon: String,
    pub ends_at: u64,
    /// How far the bar has filled.
    pub fraction: f32,
}

/// One aura icon.
#[derive(Clone, Debug, PartialEq)]
pub struct AuraFrame {
    pub aura: String,
    pub name: String,
    pub icon: Option<String>,
    pub kind: AuraKind,
    pub stacks: u8,
    pub until: Option<u64>,
    /// What is left, as a fraction of the aura's duration; `None` for an aura with no clock.
    pub remaining: Option<f32>,
    /// The holder is down, so the sweep stands still (ADR-0034).
    pub still: bool,
    /// The tick its time left is read at: the tick on screen, or for a timed aura on a holder that is
    /// down, the tick it was first seen down.
    pub clock: u64,
}

/// Both sides' frames, in the view's order. A reinforcement not yet in the fight has none. Between
/// fights, the party's alone ([`walk_frames`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudFrames {
    /// The fight's first tick, which tells one fight from the next; 0 on the walk.
    pub started: u64,
    /// The walk's frames: no fight, so no ATB, cast or aura.
    pub walk: bool,
    pub tick: u64,
    pub party: Vec<UnitFrame>,
    pub enemies: Vec<UnitFrame>,
}

impl HudFrames {
    /// Every frame, the party's first.
    pub fn all(&self) -> impl Iterator<Item = &UnitFrame> {
        self.party.iter().chain(&self.enemies)
    }
}

/// What the model keeps between frames: only what the rules above need.
#[derive(Clone, Debug, Default)]
pub struct HudModel {
    /// The fight the tracks below belong to, by its start tick.
    fight: Option<u64>,
    down_since: BTreeMap<UnitId, u64>,
}

impl HudModel {
    /// The frames for `view` at `tick`, with the screen `into` (0 to 1) of the way to the next tick,
    /// whose view is `next` if the sim has reached it. `filled` are the units whose `AtbFilled` came out
    /// this frame. `None` with no fight.
    #[allow(clippy::too_many_arguments, reason = "what a frame is made from")]
    pub fn update(
        &mut self,
        view: Option<&CombatView>,
        next: Option<&CombatView>,
        tick: u64,
        into: f32,
        filled: &[UnitId],
        content: &ContentDb,
    ) -> Option<HudFrames> {
        let Some(view) = view else {
            *self = Self::default();
            return None;
        };
        let started = view.started.0;
        if self.fight != Some(started) {
            *self = Self {
                fight: Some(started),
                ..Self::default()
            };
        }
        let into = if into.is_nan() {
            0.0
        } else {
            into.clamp(0.0, 1.0)
        };
        let mut frames = HudFrames {
            started,
            tick,
            ..HudFrames::default()
        };
        for unit in &view.units {
            if unit.status == UnitStatus::Inactive {
                continue;
            }
            // The same unit in the same fight a tick on, if it is still filling there.
            let ahead = next
                .filter(|next| next.started == view.started)
                .and_then(|next| {
                    next.units
                        .iter()
                        .find(|other| other.spawn.unit == unit.spawn.unit)
                })
                .map(|other| other.atb);
            let frame = self.frame(view, unit, ahead, tick, into, filled, content);
            match unit.spawn.team {
                Team::Party => frames.party.push(frame),
                Team::Enemy => frames.enemies.push(frame),
            }
        }
        Some(frames)
    }

    #[allow(clippy::too_many_arguments, reason = "one unit's share of `update`")]
    fn frame(
        &mut self,
        view: &CombatView,
        unit: &CombatUnitView,
        ahead: Option<u32>,
        tick: u64,
        into: f32,
        filled: &[UnitId],
        content: &ContentDb,
    ) -> UnitFrame {
        let spawn = &unit.spawn;
        let id = spawn.unit;
        let down = matches!(unit.status, UnitStatus::Dead | UnitStatus::Fled);
        let clock = if down {
            *self.down_since.entry(id).or_insert(tick)
        } else {
            self.down_since.remove(&id);
            tick
        };

        let full = view.atb_full;
        let filling = unit.status == UnitStatus::Active && unit.cast.is_none();
        let atb_shown = if filled.contains(&id) {
            1.0
        } else {
            let here = unit.atb as f32;
            let value = match ahead {
                // A reset or a cast comes next: the bar waits for its `AtbFilled`.
                Some(ahead) if filling && ahead >= unit.atb => {
                    here + (ahead - unit.atb) as f32 * into
                }
                _ => here,
            };
            fraction(value, full)
        };

        let cast = unit.cast.as_ref().map(|cast| {
            let length = AbilityId::new(&cast.ability)
                .ok()
                .and_then(|ability| content.by_id(&ability))
                .map_or(0, |def| u64::from(def.cast_ticks));
            let left = cast.ends_at.0 as f32 - tick as f32 - into;
            let gone = length as f32 - left;
            CastFrame {
                ability: cast.ability.clone(),
                name: cast.name.clone(),
                icon: cast.icon.clone(),
                ends_at: cast.ends_at.0,
                fraction: if length == 0 {
                    1.0
                } else {
                    (gone / length as f32).clamp(0.0, 1.0)
                },
            }
        });

        let auras = unit
            .auras
            .iter()
            .filter(|aura| aura.kind != AuraKind::Hidden)
            .map(|aura| {
                let duration = AuraId::new(&aura.aura)
                    .ok()
                    .and_then(|id| content.by_id(&id))
                    .and_then(|def| def.duration_ticks)
                    .filter(|ticks| *ticks > 0);
                let remaining = match (aura.until, duration) {
                    (Some(until), Some(duration)) => {
                        let left = until.0 as f32 - clock as f32 - if down { 0.0 } else { into };
                        Some((left / duration as f32).clamp(0.0, 1.0))
                    }
                    _ => None,
                };
                AuraFrame {
                    aura: aura.aura.clone(),
                    name: aura.name.clone(),
                    icon: aura.icon.clone(),
                    kind: aura.kind,
                    stacks: aura.stacks,
                    until: aura.until.map(|until| until.0),
                    remaining,
                    still: down,
                    // Only a timed aura reads it: one with no clock says the tick, so a save loaded on a
                    // down holder draws what the game drew.
                    clock: if aura.until.is_some() { clock } else { tick },
                }
            })
            .collect();

        UnitFrame {
            unit: id,
            team: spawn.team,
            name: spawn.name.clone(),
            level: spawn.level,
            class: match &spawn.visual {
                UnitVisual::Character(look) => Some(look.class.clone()),
                UnitVisual::Creature { .. } => None,
            },
            status: unit.status,
            hp: spawn.hp,
            hp_max: spawn.hp_max,
            resource: spawn.resource,
            resource_now: spawn.resource_now,
            resource_max: spawn.resource_max,
            atb: unit.atb,
            atb_full: full,
            atb_shown,
            cast,
            auras,
        }
    }
}

/// The party between fights, from `RunView.vitals` as of the tick on screen (spec 10 §3.6, D10 of
/// Phase 5): each member's name, level, HP and resource, with the unit id the next fight gives it (its
/// slot, `[COMBAT-020]`). No ATB, cast or aura: the walk has none to show.
pub fn walk_frames(vitals: &[MemberVitalsView], tick: u64) -> HudFrames {
    HudFrames {
        started: 0,
        walk: true,
        tick,
        party: vitals
            .iter()
            .map(|member| UnitFrame {
                unit: UnitId(u32::from(member.slot)),
                team: Team::Party,
                name: member.name.clone(),
                level: member.level,
                class: Some(member.class.clone()),
                status: if member.dead {
                    UnitStatus::Dead
                } else {
                    UnitStatus::Active
                },
                hp: member.hp,
                hp_max: member.hp_max,
                resource: member.resource,
                resource_now: member.resource_now,
                resource_max: member.resource_max,
                atb: 0,
                atb_full: 0,
                atb_shown: 0.0,
                cast: None,
                auras: Vec::new(),
            })
            .collect(),
        enemies: Vec::new(),
    }
}

/// `value` out of `of`, as a bar's fraction. A zero maximum is an empty bar.
pub fn fraction(value: f32, of: u32) -> f32 {
    if of == 0 {
        0.0
    } else {
        (value / of as f32).clamp(0.0, 1.0)
    }
}

/// The HP bar's words.
pub fn hp_text(frame: &UnitFrame) -> String {
    match frame.status {
        UnitStatus::Dead => "Dead".to_owned(),
        UnitStatus::Fled => "Fled".to_owned(),
        UnitStatus::Active | UnitStatus::Inactive => format!("{} / {}", frame.hp, frame.hp_max),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, OnceLock};

    use idle_content::run::{HeldWeapons, Row};
    use idle_sim::events::UnitSpawn;
    use idle_sim::snapshot::{AuraView, CastView, XpView};
    use idle_sim::state::Tick;

    use super::*;

    fn db() -> &'static Arc<ContentDb> {
        static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
        DB.get_or_init(|| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
            Arc::new(idle_content::load_dir(path).expect("the base pack"))
        })
    }

    const FULL: u32 = 1000;

    fn unit(id: u32, team: Team) -> CombatUnitView {
        CombatUnitView {
            spawn: UnitSpawn {
                unit: UnitId(id),
                team,
                row: Row::Front,
                index: 0,
                source: "creature:test".to_owned(),
                name: format!("Unit {id}"),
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
            },
            status: UnitStatus::Active,
            atb: 0,
            cast: None,
            xp: None,
            auras: Vec::new(),
        }
    }

    fn view(started: u64, units: Vec<CombatUnitView>) -> CombatView {
        CombatView {
            pack: None,
            started: Tick(started),
            atb_full: FULL,
            units,
        }
    }

    fn with_atb(atb: u32) -> CombatView {
        let mut one = unit(0, Team::Party);
        one.atb = atb;
        view(10, vec![one])
    }

    fn renew(until: u64) -> AuraView {
        AuraView {
            aura: "aura:priest.renew".to_owned(),
            name: "Renew".to_owned(),
            icon: Some("Spell_Holy_Renew".to_owned()),
            kind: AuraKind::Buff,
            stacks: 1,
            until: Some(Tick(until)),
        }
    }

    // [PRES-040] Every number on a frame is the view's, and each side gets its own column.
    #[test]
    fn a_frame_says_what_the_view_says() {
        let mut enemy = unit(5, Team::Enemy);
        enemy.spawn.hp = 7;
        let mut later = unit(6, Team::Enemy);
        later.status = UnitStatus::Inactive;
        let fight = view(10, vec![unit(0, Team::Party), enemy, later]);
        let frames = HudModel::default()
            .update(Some(&fight), None, 12, 0.0, &[], db())
            .expect("a fight");
        assert_eq!(frames.started, 10);
        assert_eq!(frames.party.len(), 1);
        assert_eq!(
            frames.enemies.len(),
            1,
            "a reinforcement waits for its frame"
        );
        let shown = &frames.enemies[0];
        assert_eq!((shown.hp, shown.hp_max), (7, 100));
        assert_eq!((shown.resource_now, shown.resource_max), (10, 40));
        assert_eq!(shown.resource, Some(Resource::Mana));
        assert_eq!(hp_text(shown), "7 / 100");
        assert_eq!(
            HudModel::default().update(None, None, 12, 0.0, &[], db()),
            None
        );
    }

    // [PRES-040] D10 of Phase 5: on the walk the party's frames say what the vitals view says, a member
    // carried dead reads Dead, and the frame has no ATB, cast or aura.
    #[test]
    fn the_walks_frames_say_what_the_vitals_say() {
        let member = |slot: u8, hp: u32, dead: bool| MemberVitalsView {
            slot,
            name: format!("Member {slot}"),
            level: 14,
            class: "class:rogue".to_owned(),
            hp,
            hp_max: 300,
            resource: Some(Resource::Energy),
            resource_now: 640,
            resource_max: 1000,
            dead,
            xp: XpView { xp: 30, next: 120 },
        };
        let frames = walk_frames(&[member(0, 210, false), member(3, 0, true)], 77);
        assert!(frames.walk);
        assert_eq!((frames.tick, frames.enemies.len()), (77, 0));
        let ids: Vec<_> = frames.party.iter().map(|f| f.unit).collect();
        assert_eq!(ids, [UnitId(0), UnitId(3)]);
        let first = &frames.party[0];
        assert_eq!((first.hp, first.hp_max), (210, 300));
        assert_eq!(
            (first.resource, first.resource_now, first.resource_max),
            (Some(Resource::Energy), 640, 1000)
        );
        assert_eq!(first.class.as_deref(), Some("class:rogue"));
        assert_eq!(hp_text(first), "210 / 300");
        assert_eq!(hp_text(&frames.party[1]), "Dead");
        assert!(first.cast.is_none() && first.auras.is_empty() && first.atb_shown == 0.0);
    }

    // [PRES-040] ATB is linear between the tick's value and the next tick's, exact on the tick, stands
    // with no next value or before a reset, and snaps full on `AtbFilled`.
    #[test]
    fn atb_runs_between_known_values_and_snaps_on_filled() {
        let mut model = HudModel::default();
        let mut at = |atb, next: Option<u32>, into, filled: &[UnitId]| {
            let ahead = next.map(with_atb);
            model
                .update(Some(&with_atb(atb)), ahead.as_ref(), 11, into, filled, db())
                .expect("a fight")
                .party[0]
                .atb_shown
        };
        assert_eq!(at(100, None, 0.5, &[]), 0.1, "nothing known past the tick");
        assert_eq!(at(200, Some(400), 0.0, &[]), 0.2, "on the tick, the view");
        assert_eq!(at(200, Some(400), 0.5, &[]), 0.3, "halfway to the next");
        assert_eq!(at(200, Some(400), 1.0, &[]), 0.4, "and no further");
        assert_eq!(at(950, Some(0), 0.9, &[]), 0.95, "a reset next: it waits");
        assert_eq!(at(0, Some(100), 0.0, &[UnitId(0)]), 1.0, "snapped full");
        let other_fight = view(99, vec![unit(0, Team::Party)]);
        let frames = HudModel::default()
            .update(Some(&with_atb(200)), Some(&other_fight), 11, 0.5, &[], db())
            .expect("a fight");
        assert_eq!(
            frames.party[0].atb_shown, 0.2,
            "the next fight is not the next value"
        );
    }

    // ATB stands for a unit that is not filling: casting, or down.
    #[test]
    fn atb_stands_while_casting_or_down() {
        let mut model = HudModel::default();
        let mut one = unit(0, Team::Party);
        one.atb = 100;
        model.update(Some(&view(10, vec![one.clone()])), None, 10, 0.0, &[], db());
        one.atb = 200;
        one.status = UnitStatus::Dead;
        let frames = model
            .update(Some(&view(10, vec![one])), None, 11, 0.5, &[], db())
            .expect("a fight");
        assert_eq!(frames.party[0].atb_shown, 0.2);
    }

    fn fireball(ends_at: u64) -> CastView {
        CastView {
            ability: "ability:mage.fireball".to_owned(),
            name: "Fireball".to_owned(),
            icon: "Spell_Fire_FlameBolt".to_owned(),
            targets: vec![UnitId(5)],
            ends_at: Tick(ends_at),
        }
    }

    fn cast_ticks() -> u64 {
        let id = AbilityId::new("ability:mage.fireball").expect("an id");
        u64::from(db().by_id(&id).expect("fireball").cast_ticks)
    }

    fn casting(started: u64, ends_at: u64) -> CombatView {
        let mut one = unit(0, Team::Party);
        one.cast = Some(fireball(ends_at));
        view(started, vec![one])
    }

    // A cast's bar runs over the ability's `cast_ticks` to `ends_at`, whatever the model saw before, so a
    // save loaded mid-cast draws what the game drew (spec 10's change log, task 4.0.2); a hasted cast
    // starts part filled and still fills as it resolves.
    #[test]
    fn a_cast_bar_runs_over_cast_ticks_to_its_end() {
        let length = cast_ticks();
        assert!(length >= 10, "fireball has a cast");
        let fraction = |model: &mut HudModel, ends, tick, into| {
            model
                .update(Some(&casting(10, ends)), None, tick, into, &[], db())
                .expect("a fight")
                .party[0]
                .cast
                .as_ref()
                .expect("a cast")
                .fraction
        };
        let ends = 20 + length;
        let mut seen = HudModel::default();
        seen.update(Some(&with_atb(0)), None, 19, 0.0, &[], db());
        assert_eq!(fraction(&mut seen, ends, 20, 0.0), 0.0);
        let half = 20 + length / 2;
        let want = (length / 2) as f32 / length as f32;
        assert_eq!(fraction(&mut seen, ends, half, 0.0), want);
        assert_eq!(
            fraction(&mut HudModel::default(), ends, half, 0.0),
            want,
            "loaded"
        );
        assert_eq!(fraction(&mut seen, ends, ends, 0.0), 1.0);

        // Hasted to 4 ticks: part filled at once, full at its end.
        let hasted = fraction(&mut HudModel::default(), 24, 20, 0.0);
        assert_eq!(hasted, (length - 4) as f32 / length as f32);
        assert_eq!(fraction(&mut HudModel::default(), 24, 24, 0.0), 1.0);
    }

    // ADR-0034: an aura's sweep is its time left over its duration, and stands still while its holder is
    // down, from the first tick seen down; a hidden aura has no icon.
    #[test]
    fn an_auras_sweep_stands_still_while_its_holder_is_down() {
        let id = AuraId::new("aura:priest.renew").expect("an id");
        let duration = db()
            .by_id(&id)
            .and_then(|def| def.duration_ticks)
            .expect("renew lasts") as f32;
        let mut holder = unit(0, Team::Party);
        let mut hidden = renew(500);
        hidden.kind = AuraKind::Hidden;
        holder.auras = vec![renew(110), hidden];
        let mut model = HudModel::default();
        let left = |model: &mut HudModel, holder: &CombatUnitView, tick| {
            let frames = model
                .update(
                    Some(&view(10, vec![holder.clone()])),
                    None,
                    tick,
                    0.0,
                    &[],
                    db(),
                )
                .expect("a fight");
            assert_eq!(frames.party[0].auras.len(), 1, "the hidden one has no icon");
            let aura = frames.party[0].auras[0].clone();
            (aura.remaining.expect("a clock"), aura.still)
        };
        assert_eq!(left(&mut model, &holder, 20), (90.0 / duration, false));
        holder.status = UnitStatus::Dead;
        assert_eq!(left(&mut model, &holder, 30), (80.0 / duration, true));
        assert_eq!(
            left(&mut model, &holder, 60),
            (80.0 / duration, true),
            "still"
        );
        holder.status = UnitStatus::Active;
        holder.auras = vec![renew(140)];
        assert_eq!(left(&mut model, &holder, 61), (79.0 / duration, false));
    }

    // ADR-0034: a spawn already down is still from the start.
    #[test]
    fn a_spawn_already_down_is_still_from_the_start() {
        let mut holder = unit(0, Team::Party);
        holder.status = UnitStatus::Dead;
        holder.spawn.hp = 0;
        holder.auras = vec![renew(110)];
        let mut model = HudModel::default();
        let first = model
            .update(
                Some(&view(10, vec![holder.clone()])),
                None,
                10,
                0.0,
                &[],
                db(),
            )
            .expect("a fight")
            .party[0]
            .auras[0]
            .remaining;
        let later = model
            .update(Some(&view(10, vec![holder])), None, 50, 0.7, &[], db())
            .expect("a fight")
            .party[0]
            .auras[0]
            .remaining;
        assert_eq!(first, later);
    }
}
