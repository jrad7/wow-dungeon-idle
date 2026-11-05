//! What the unit frames say, from the fight as of the tick on screen, with no Bevy (spec 10 §3.6,
//! `[PRES-040]`, ADR-0034).
//!
//! Every number is the view's: [`Frames::shown`](crate::player::frames::Frames::shown) is
//! `snapshot().combat` for the presented tick, so a frame needs no event to stand up, and a save loaded
//! into a fight draws from its first view. Three things move between ticks or need a tick the view does
//! not keep, and each has one rule here:
//!
//! - **ATB** is linear on the last two values the view gave, carried into the tick by the fraction of
//!   it the screen has played, never past a full bar. `AtbFilled` snaps it full, and the next value
//!   starts a fresh line, so no slope runs across the reset (`[PRES-040]`).
//! - **A cast's bar** runs from the tick its cast was first seen in a fight already on screen to its
//!   `ends_at`. A cast that was there when the model first saw the fight, as on a save loaded mid-cast,
//!   has no start in the view, so it is sized from the ability's `cast_ticks` (spec 10's change log,
//!   task 4.0.2). The two differ only for a cast under a `cast_time_mod`.
//! - **An aura's sweep** is `until` less the tick, over the aura's `duration_ticks`. While its holder is
//!   down the sweep stands still, from the first tick the model saw it `Dead` or `Fled` (ADR-0034); a
//!   spawn with `hp: 0` is down from the start.

use std::collections::BTreeMap;

use idle_content::ContentDb;
use idle_content::abilities::AuraKind;
use idle_content::common::Resource;
use idle_content::id::{AbilityId, AuraId};
use idle_sim::events::UnitVisual;
use idle_sim::snapshot::{CombatUnitView, CombatView, UnitStatus};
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
}

/// Both sides' frames, in the view's order. A reinforcement not yet in the fight has none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudFrames {
    /// The fight's first tick, which tells one fight from the next.
    pub started: u64,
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

/// The last two ATB values, each with its tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct AtbLine {
    before: Option<(u64, u32)>,
    last: Option<(u64, u32)>,
}

impl AtbLine {
    fn note(&mut self, tick: u64, value: u32) {
        match self.last {
            Some((at, _)) if at == tick => self.last = Some((tick, value)),
            Some(last) => {
                self.before = Some(last);
                self.last = Some((tick, value));
            }
            None => self.last = Some((tick, value)),
        }
    }

    /// Where the line is `into` a tick past its last value, in bar units.
    fn at(&self, into: f32) -> Option<f32> {
        let (before, last) = (self.before?, self.last?);
        let ticks = last.0.checked_sub(before.0).filter(|ticks| *ticks > 0)?;
        let rise = last.1.checked_sub(before.1)?;
        Some(last.1 as f32 + rise as f32 / ticks as f32 * into)
    }
}

/// What the model keeps between frames: only what the rules above need.
#[derive(Clone, Debug, Default)]
pub struct HudModel {
    /// The fight the tracks below belong to, by its start tick.
    fight: Option<u64>,
    atb: BTreeMap<UnitId, AtbLine>,
    /// Each unit's cast, as `(ability, ends_at)`, and the tick its bar starts from.
    casts: BTreeMap<UnitId, ((String, u64), u64)>,
    down_since: BTreeMap<UnitId, u64>,
}

impl HudModel {
    /// The frames for `view` at `tick`, with the screen `into` (0 to 1) of the way to the next tick.
    /// `filled` are the units whose `AtbFilled` came out this frame. `None` with no fight.
    pub fn update(
        &mut self,
        view: Option<&CombatView>,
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
        let fresh = self.fight != Some(started);
        if fresh {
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
            let frame = self.frame(view, unit, tick, into, fresh, filled, content);
            match unit.spawn.team {
                Team::Party => frames.party.push(frame),
                Team::Enemy => frames.enemies.push(frame),
            }
        }
        // A cast that ended, or a unit that got up, leaves nothing behind.
        let casting: Vec<UnitId> = view
            .units
            .iter()
            .filter(|unit| unit.cast.is_some())
            .map(|unit| unit.spawn.unit)
            .collect();
        self.casts.retain(|unit, _| casting.contains(unit));
        Some(frames)
    }

    #[allow(clippy::too_many_arguments, reason = "one unit's share of `update`")]
    fn frame(
        &mut self,
        view: &CombatView,
        unit: &CombatUnitView,
        tick: u64,
        into: f32,
        fresh: bool,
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
        let line = self.atb.entry(id).or_default();
        let atb_shown = if filled.contains(&id) {
            *line = AtbLine::default();
            1.0
        } else {
            line.note(tick, unit.atb);
            let moving = unit.status == UnitStatus::Active && unit.cast.is_none();
            let value = if moving {
                line.at(into).unwrap_or(unit.atb as f32)
            } else {
                unit.atb as f32
            };
            fraction(value.min(full as f32), full)
        };

        let cast = unit.cast.as_ref().map(|cast| {
            let key = (cast.ability.clone(), cast.ends_at.0);
            let start = match self.casts.get(&id) {
                Some((known, start)) if *known == key => *start,
                _ => {
                    let start = if fresh {
                        let ticks = AbilityId::new(&cast.ability)
                            .ok()
                            .and_then(|ability| content.by_id(&ability))
                            .map_or(0, |def| u64::from(def.cast_ticks));
                        cast.ends_at.0.saturating_sub(ticks)
                    } else {
                        tick
                    };
                    self.casts.insert(id, (key, start));
                    start
                }
            };
            let length = cast.ends_at.0.saturating_sub(start);
            let gone = (tick.saturating_sub(start)) as f32 + into;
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
    use idle_sim::snapshot::{AuraView, CastView};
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
            .update(Some(&fight), 12, 0.0, &[], db())
            .expect("a fight");
        assert_eq!(frames.started, 10);
        assert_eq!(frames.party.len(), 1);
        assert_eq!(frames.enemies.len(), 1, "a reinforcement waits for its frame");
        let shown = &frames.enemies[0];
        assert_eq!((shown.hp, shown.hp_max), (7, 100));
        assert_eq!((shown.resource_now, shown.resource_max), (10, 40));
        assert_eq!(shown.resource, Some(Resource::Mana));
        assert_eq!(hp_text(shown), "7 / 100");
        assert_eq!(HudModel::default().update(None, 12, 0.0, &[], db()), None);
    }

    // [PRES-040] ATB is linear on the last two values, exact on the tick, never past full, and snaps on
    // `AtbFilled` with no line across the reset.
    #[test]
    fn atb_runs_on_the_last_two_values_and_snaps_on_filled() {
        let mut model = HudModel::default();
        let at = |model: &mut HudModel, atb, tick, into, filled: &[UnitId]| {
            model
                .update(Some(&with_atb(atb)), tick, into, filled, db())
                .expect("a fight")
                .party[0]
                .atb_shown
        };
        assert_eq!(at(&mut model, 100, 10, 0.5, &[]), 0.1, "one value is no line");
        assert_eq!(at(&mut model, 200, 11, 0.0, &[]), 0.2, "on the tick, the view");
        assert_eq!(at(&mut model, 200, 11, 0.5, &[]), 0.25, "halfway to the next");
        assert_eq!(at(&mut model, 950, 12, 0.9, &[]), 1.0, "never past full");
        assert_eq!(at(&mut model, 0, 13, 0.0, &[UnitId(0)]), 1.0, "snapped full");
        assert_eq!(at(&mut model, 0, 13, 0.5, &[]), 0.0, "and no line across the reset");
        assert_eq!(at(&mut model, 100, 14, 0.5, &[]), 0.15, "a fresh line");
    }

    // ATB stands for a unit that is not filling: casting, or down.
    #[test]
    fn atb_stands_while_casting_or_down() {
        let mut model = HudModel::default();
        let mut one = unit(0, Team::Party);
        one.atb = 100;
        model.update(Some(&view(10, vec![one.clone()])), 10, 0.0, &[], db());
        one.atb = 200;
        one.status = UnitStatus::Dead;
        let frames = model
            .update(Some(&view(10, vec![one])), 11, 0.5, &[], db())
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

    // A cast seen to start runs from that tick; one already going when the fight was first seen, as on a
    // loaded save, is sized from the ability's `cast_ticks` (spec 10's change log, task 4.0.2).
    #[test]
    fn a_cast_bar_runs_from_its_start_or_from_cast_ticks() {
        let length = cast_ticks();
        assert!(length > 4, "fireball has a cast");
        let fraction = |model: &mut HudModel, fight: &CombatView, tick| {
            model
                .update(Some(fight), tick, 0.0, &[], db())
                .expect("a fight")
                .party[0]
                .cast
                .as_ref()
                .expect("a cast")
                .fraction
        };
        // Seen to start at 20, in a fight on screen since 10, ending 4 ticks later: hasted.
        let mut live = HudModel::default();
        live.update(Some(&with_atb(0)), 19, 0.0, &[], db());
        assert_eq!(fraction(&mut live, &casting(10, 24), 20), 0.0);
        assert_eq!(fraction(&mut live, &casting(10, 24), 22), 0.5);
        assert_eq!(fraction(&mut live, &casting(10, 24), 24), 1.0);

        // The same cast with the fight first seen mid-cast.
        let mut loaded = HudModel::default();
        let ends = 20 + length;
        let half = ends - length / 2;
        let want = (length - (ends - half)) as f32 / length as f32;
        assert_eq!(fraction(&mut loaded, &casting(10, ends), half), want);

        // Gone and back: a new cast, a new start.
        live.update(Some(&with_atb(0)), 25, 0.0, &[], db());
        assert_eq!(fraction(&mut live, &casting(10, 40), 30), 0.0);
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
                .update(Some(&view(10, vec![holder.clone()])), tick, 0.0, &[], db())
                .expect("a fight");
            assert_eq!(frames.party[0].auras.len(), 1, "the hidden one has no icon");
            let aura = frames.party[0].auras[0].clone();
            (aura.remaining.expect("a clock"), aura.still)
        };
        assert_eq!(left(&mut model, &holder, 20), (90.0 / duration, false));
        holder.status = UnitStatus::Dead;
        assert_eq!(left(&mut model, &holder, 30), (80.0 / duration, true));
        assert_eq!(left(&mut model, &holder, 60), (80.0 / duration, true), "still");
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
            .update(Some(&view(10, vec![holder.clone()])), 10, 0.0, &[], db())
            .expect("a fight")
            .party[0]
            .auras[0]
            .remaining;
        let later = model
            .update(Some(&view(10, vec![holder])), 50, 0.7, &[], db())
            .expect("a fight")
            .party[0]
            .auras[0]
            .remaining;
        assert_eq!(first, later);
    }
}
