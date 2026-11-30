//! What the unit frames say, from the fight as of the tick on screen, with no Bevy (spec 10 §3.6,
//! `[PRES-040]`, ADR-0034).
//!
//! Every number is the view's: [`Frames::shown`](crate::player::frames::Frames::shown) is
//! `snapshot().combat` for the presented tick, so a frame needs no event to stand up, and a save loaded
//! into a fight draws from its first view. A party frame's XP bar is the view's `xp` over `next`, and
//! none at the level cap (issue #3: the ATB bar is no longer drawn; the mechanic is unchanged). Two
//! things move between ticks or need a tick the view does not keep, and each has one rule here:
//!
//! - **A cast's bar** runs from `ends_at` less the ability's `cast_ticks` to `ends_at`. The view keeps
//!   no start (spec 10's change log, task 4.0.2), and a rule from the tick a cast was first seen would
//!   draw a save loaded mid-cast differently from the game that made it. Under a `cast_time_mod` the
//!   bar starts part filled, or waits empty a tick or two, and still fills as the cast resolves.
//! - **An aura's sweep** is `until` less the tick, over the aura's `duration_ticks`. While its holder is
//!   down the sweep stands still, from the first tick the model saw it `Dead` or `Fled` (ADR-0034); a
//!   spawn with `hp: 0` is down from the start.
//!
//! An untimed buff that every party member not down carries with the same stacks (a boon, a party buff
//! such as Power Word: Fortitude) is taken off every party frame and shown once, in
//! [`HudFrames::party_auras`] (issue #13, [`party_auras`]); timed buffs, debuffs and one hero's own
//! untimed buffs stay on their frames.

use std::collections::{BTreeMap, BTreeSet};

use idle_content::ContentDb;
use idle_content::abilities::AuraKind;
use idle_content::common::{Rarity, Resource};
use idle_content::id::{AbilityId, AuraId, kind};
use idle_content::run::{Classification, CreatureKind};
use idle_sim::events::UnitVisual;
use idle_sim::snapshot::{CombatUnitView, CombatView, MemberVitalsView, UnitStatus, XpView};
use idle_sim::state::{TICKS_PER_SEC, Team, UnitId};

use crate::hall::model::{race_id_portrait, spec_icon_by_id, spec_line_by_id};

/// What a hero's frame shows of their spec (issue #41, `[PRES-128]`): the spec's icon as content
/// names it (`SpecDef.icon`), and the "Holy Priest" line its hover reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecMark {
    /// The client icon; `None` for a spec content gives none.
    pub icon: Option<String>,
    pub line: String,
}

impl SpecMark {
    /// The mark of the spec `spec` (a content id); `None` for a spec the pack does not have.
    pub fn of(content: &ContentDb, spec: &str) -> Option<Self> {
        Some(Self {
            line: spec_line_by_id(content, spec)?,
            icon: spec_icon_by_id(content, spec).map(|icon| icon.0),
        })
    }
}

/// One unit's frame.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitFrame {
    pub unit: UnitId,
    pub team: Team,
    pub name: String,
    pub level: u8,
    /// A hero's class content id, for its colour; `None` for a creature.
    pub class: Option<String>,
    /// A hero's race portrait, the client path `races.json` names for their race and gender, for the
    /// Native HUD's party frame (issue #36, `[PRES-128]`); `None` for a creature, and for a hero whose
    /// race gives none.
    pub portrait: Option<String>,
    /// A hero's spec, its icon and its "Holy Priest" line, for the Native party frame (issue #41,
    /// `[PRES-128]`); `None` for a creature, and for a spec the pack does not have.
    pub spec: Option<SpecMark>,
    /// A creature's rank and kind from its def, for the Native enemy frame's border and portrait
    /// (issue #36 D1, D2, `[PRES-128]`); `None` for a hero, and for a creature content does not know.
    pub classification: Option<Classification>,
    pub kind: Option<CreatureKind>,
    pub status: UnitStatus,
    pub hp: u32,
    pub hp_max: u32,
    pub resource: Option<Resource>,
    pub resource_now: u32,
    pub resource_max: u32,
    /// The XP bar's fraction, a party frame's alone; `None` for an enemy and a hero at the level cap.
    pub xp: Option<f32>,
    pub cast: Option<CastFrame>,
    /// Shown auras, in the view's order; hidden ones are left out.
    pub auras: Vec<AuraFrame>,
    /// A hero's learned abilities with their quality, in learn order, for the hotbar under a party
    /// frame (issue #68, `[PRES-140]`): in a fight the spawn's, on the walk the vitals' (issue #69).
    /// Empty for a creature.
    pub abilities: Vec<(String, Rarity)>,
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
    /// Seconds to go, as of the screen ([`cast_secs_left`]).
    pub secs_left: f32,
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
    /// The walk's frames: no fight, so no cast or aura.
    pub walk: bool,
    pub tick: u64,
    pub party: Vec<UnitFrame>,
    pub enemies: Vec<UnitFrame>,
    /// The party's shared untimed buffs (issue #13), shown once under the party frames and on no party
    /// frame ([`party_auras`]); none on the walk.
    pub party_auras: Vec<AuraFrame>,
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
    /// for the cast bars and aura sweeps. `None` with no fight.
    pub fn update(
        &mut self,
        view: Option<&CombatView>,
        tick: u64,
        into: f32,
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
            let frame = self.frame(unit, tick, into, content);
            match unit.spawn.team {
                Team::Party => frames.party.push(frame),
                Team::Enemy => frames.enemies.push(frame),
            }
        }
        frames.party_auras = party_auras(&mut frames.party);
        Some(frames)
    }

    fn frame(
        &mut self,
        unit: &CombatUnitView,
        tick: u64,
        into: f32,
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
                secs_left: cast_secs_left(cast.ends_at.0, tick, into),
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

        let creature = match &spawn.visual {
            UnitVisual::Creature { .. } => content
                .table::<kind::Creature>()
                .key_str(&spawn.source)
                .map(|key| content.get(key)),
            UnitVisual::Character(_) => None,
        };
        UnitFrame {
            unit: id,
            team: spawn.team,
            name: spawn.name.clone(),
            level: spawn.level,
            class: match &spawn.visual {
                UnitVisual::Character(look) => Some(look.class.clone()),
                UnitVisual::Creature { .. } => None,
            },
            portrait: match &spawn.visual {
                UnitVisual::Character(look) => {
                    race_id_portrait(content, look.race_id, look.appearance.gender)
                }
                UnitVisual::Creature { .. } => None,
            },
            // A hero's spawn names their spec (`UnitSpawn.source`), randoms' too.
            spec: match &spawn.visual {
                UnitVisual::Character(_) => SpecMark::of(content, &spawn.source),
                UnitVisual::Creature { .. } => None,
            },
            classification: creature.map(|def| def.classification),
            kind: creature.map(|def| def.kind),
            status: unit.status,
            hp: spawn.hp,
            hp_max: spawn.hp_max,
            resource: spawn.resource,
            resource_now: spawn.resource_now,
            resource_max: spawn.resource_max,
            xp: unit.xp.and_then(xp_fraction),
            cast,
            auras,
            abilities: spawn.abilities.clone(),
        }
    }
}

/// The party's shared untimed buffs (issue #13, D1 (a)): an aura with no clock (`until` is `None`) that
/// is a buff, carried with the same id and stacks by every party frame whose unit is not `Dead` or
/// `Fled`. They are returned in the order the first such frame lists them, and every aura with one of
/// their ids is taken off every party frame, a down one's too. With no living holder, none and no
/// change.
pub fn party_auras(party: &mut [UnitFrame]) -> Vec<AuraFrame> {
    let mut holders = party
        .iter()
        .filter(|frame| !matches!(frame.status, UnitStatus::Dead | UnitStatus::Fled));
    let Some(first) = holders.next() else {
        return Vec::new();
    };
    let others: Vec<&UnitFrame> = holders.collect();
    let shared: Vec<AuraFrame> = first
        .auras
        .iter()
        .filter(|aura| aura.until.is_none() && aura.kind == AuraKind::Buff)
        .filter(|aura| {
            others.iter().all(|frame| {
                frame
                    .auras
                    .iter()
                    .any(|held| held.aura == aura.aura && held.stacks == aura.stacks)
            })
        })
        .cloned()
        .collect();
    let ids: BTreeSet<&str> = shared.iter().map(|aura| aura.aura.as_str()).collect();
    if !ids.is_empty() {
        for frame in party.iter_mut() {
            frame.auras.retain(|aura| !ids.contains(aura.aura.as_str()));
        }
    }
    shared
}

/// The party between fights, from `RunView.vitals` as of the tick on screen (spec 10 §3.6, D10 of
/// Phase 5): each member's name, level, HP and resource, with the unit id the next fight gives it (its
/// slot, `[COMBAT-020]`), its XP bar, and its learned abilities for the hotbar (issue #69). No cast or
/// aura: the walk has none to show.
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
                // The walk's vitals carry no look or spec: the HUD fills them in from the run's party.
                portrait: None,
                spec: None,
                classification: None,
                kind: None,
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
                xp: xp_fraction(member.xp),
                cast: None,
                auras: Vec::new(),
                abilities: member.abilities.clone(),
            })
            .collect(),
        enemies: Vec::new(),
        party_auras: Vec::new(),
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

/// The XP bar's fraction: XP into the level over what it needs. `None` at the level cap, where the
/// view says it needs nothing (issue #3 D4: no bar rather than a full one).
pub fn xp_fraction(xp: XpView) -> Option<f32> {
    (xp.next > 0).then(|| (xp.xp as f32 / xp.next as f32).clamp(0.0, 1.0))
}

/// The HP bar's figures (issue #6, design A): `4.2K | 87%`, HP shortened as the damage meter does and
/// its percent of the maximum, rounded; "Dead" or "Fled" in their place.
pub fn hp_text(frame: &UnitFrame) -> String {
    match frame.status {
        UnitStatus::Dead => "Dead".to_owned(),
        UnitStatus::Fled => "Fled".to_owned(),
        UnitStatus::Active | UnitStatus::Inactive => format!(
            "{} | {}%",
            crate::hud::meter::format_amount(u64::from(frame.hp)),
            hp_percent(frame.hp, frame.hp_max)
        ),
    }
}

/// `hp` of `max` as a whole percent, rounded half up; 0 of a zero maximum. Never 0 while any HP is left,
/// nor 100 while any is gone, so a frame never says a living unit is dead or a hurt one whole.
pub fn hp_percent(hp: u32, max: u32) -> u32 {
    if max == 0 {
        return 0;
    }
    let (hp, max) = (u64::from(hp.min(max)), u64::from(max));
    let rounded = ((hp * 100 + max / 2) / max) as u32;
    if hp > 0 && hp < max {
        rounded.clamp(1, 99)
    } else {
        rounded
    }
}

/// A cast's seconds left, at `tick` with the screen `into` of the way to the next: `ends_at` less both,
/// in seconds, never below 0.
pub fn cast_secs_left(ends_at: u64, tick: u64, into: f32) -> f32 {
    let left = ends_at as f32 - tick as f32 - into;
    (left / TICKS_PER_SEC as f32).max(0.0)
}

/// A cast bar's time text: its seconds left to one decimal, `1.4`.
pub fn cast_time_text(secs_left: f32) -> String {
    format!("{:.1}", secs_left.max(0.0))
}

/// The seconds under an aura's icon (issue #6, design A): whole seconds left as of its clock, rounded up,
/// shown only under a minute; none for an aura with no clock or none left.
pub fn aura_secs_text(aura: &AuraFrame) -> Option<String> {
    let left = aura.until?.saturating_sub(aura.clock);
    let secs = left.div_ceil(TICKS_PER_SEC);
    (secs > 0 && secs < 60).then(|| secs.to_string())
}

/// A bar's words on a Native frame (issue #36 D3 (a), the client's "Status Bar Text"): `cur / max`,
/// each as `amount` writes it; "Dead" or "Fled" on a down unit's health bar.
pub fn native_bar_text(frame: &UnitFrame, cur: String, max: String) -> String {
    match frame.status {
        UnitStatus::Dead => "Dead".to_owned(),
        UnitStatus::Fled => "Fled".to_owned(),
        UnitStatus::Active | UnitStatus::Inactive => format!("{cur} / {max}"),
    }
}

/// The time left under a Native aura icon (issue #36 D3 (a)): the client's `SecondsToTimeAbbrev`
/// (`UIParent.lua`, with `GlobalStrings.lua`'s `*_ONELETTER_ABBR`), as of the aura's clock. Over a day
/// in days, over an hour in hours, over a minute in minutes, each rounded up; else whole seconds,
/// dropped as the client's `%d` drops them. Whether it is under a minute, which the client draws in
/// white rather than gold (`BuffFrame_UpdateDuration`, `BUFF_DURATION_WARNING_TIME`). `None` for an
/// aura with no clock or none left.
pub fn native_aura_time(aura: &AuraFrame) -> Option<(String, bool)> {
    let left = aura.until?.saturating_sub(aura.clock);
    if left == 0 {
        return None;
    }
    let over = |secs: u64| left > secs * TICKS_PER_SEC;
    let up = |secs: u64| left.div_ceil(secs * TICKS_PER_SEC);
    let text = if over(86_400) {
        format!("{} d", up(86_400))
    } else if over(3_600) {
        format!("{} h", up(3_600))
    } else if over(60) {
        format!("{} m", up(60))
    } else {
        format!("{} s", left / TICKS_PER_SEC)
    };
    Some((text, !over(60)))
}

/// Each party member's race portrait by the unit id fights give them (their slot, `[COMBAT-020]`),
/// from the run's party: for the walk's frames, whose vitals carry no look (issue #36).
pub fn party_portraits(
    party: &[idle_sim::events::PartyMemberView],
    content: &ContentDb,
) -> BTreeMap<UnitId, String> {
    party
        .iter()
        .filter_map(|member| {
            let look = &member.look;
            race_id_portrait(content, look.race_id, look.appearance.gender)
                .map(|path| (UnitId(u32::from(member.slot)), path))
        })
        .collect()
}

/// Each party member's spec mark by the unit id fights give them, from the run's party: for the
/// walk's frames, whose vitals carry no spec (issue #41), as `party_portraits` does for faces.
pub fn party_specs(
    party: &[idle_sim::events::PartyMemberView],
    content: &ContentDb,
) -> BTreeMap<UnitId, SpecMark> {
    party
        .iter()
        .filter_map(|member| {
            SpecMark::of(content, &member.spec).map(|mark| (UnitId(u32::from(member.slot)), mark))
        })
        .collect()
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
                abilities: Vec::new(),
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

    fn untimed(id: &str, kind: AuraKind, stacks: u8) -> AuraView {
        AuraView {
            aura: id.to_owned(),
            name: id.to_owned(),
            icon: None,
            kind,
            stacks,
            until: None,
        }
    }

    fn ids(auras: &[AuraFrame]) -> Vec<&str> {
        auras.iter().map(|aura| aura.aura.as_str()).collect()
    }

    fn shown(units: Vec<CombatUnitView>) -> HudFrames {
        HudModel::default()
            .update(Some(&view(10, units)), 20, 0.0, db())
            .expect("a fight")
    }

    // [PRES-047] issue #13: an untimed buff every living hero carries leaves every frame for the row;
    // one only some carry, a timed buff and an untimed debuff stay where they are.
    #[test]
    fn shared_untimed_buffs_leave_the_frames() {
        let (a, b, d) = ("aura:a", "aura:b", "aura:d");
        let party: Vec<_> = (0..3)
            .map(|id| {
                let mut hero = unit(id, Team::Party);
                hero.auras = vec![
                    untimed(a, AuraKind::Buff, 1),
                    renew(500),
                    untimed(d, AuraKind::Debuff, 1),
                ];
                if id > 0 {
                    hero.auras.insert(1, untimed(b, AuraKind::Buff, 1));
                }
                hero
            })
            .collect();
        let frames = shown(party);
        assert_eq!(ids(&frames.party_auras), [a]);
        assert_eq!(ids(&frames.party[0].auras), ["aura:priest.renew", d]);
        for frame in &frames.party[1..] {
            assert_eq!(ids(&frame.auras), [b, "aura:priest.renew", d]);
        }
    }

    // [PRES-047] issue #13: a down hero neither holds the row back nor keeps a shared buff on its frame.
    #[test]
    fn a_down_hero_does_not_hold_back_the_row() {
        let a = "aura:a";
        let mut living = unit(0, Team::Party);
        living.auras = vec![untimed(a, AuraKind::Buff, 1)];
        let mut other = living.clone();
        other.spawn.unit = UnitId(1);
        let mut dead_without = unit(2, Team::Party);
        dead_without.status = UnitStatus::Dead;
        let mut dead_with = living.clone();
        dead_with.spawn.unit = UnitId(3);
        dead_with.status = UnitStatus::Dead;
        let mut fled_with = dead_with.clone();
        fled_with.spawn.unit = UnitId(4);
        fled_with.status = UnitStatus::Fled;
        let frames = shown(vec![living, other, dead_without, dead_with, fled_with]);
        assert_eq!(ids(&frames.party_auras), [a]);
        assert!(frames.party.iter().all(|frame| frame.auras.is_empty()));
    }

    // [PRES-047] issue #13: the same buff at different stacks is not shared.
    #[test]
    fn different_stacks_stay_on_the_frames() {
        let a = "aura:a";
        let mut one = unit(0, Team::Party);
        one.auras = vec![untimed(a, AuraKind::Buff, 2)];
        let mut two = unit(1, Team::Party);
        two.auras = vec![untimed(a, AuraKind::Buff, 1)];
        let frames = shown(vec![one, two]);
        assert!(frames.party_auras.is_empty());
        assert_eq!(ids(&frames.party[0].auras), [a]);
        assert_eq!(ids(&frames.party[1].auras), [a]);
    }

    // [PRES-047] issue #13: with every hero down there is no row, and the frames keep their auras.
    #[test]
    fn no_living_holder_no_row() {
        let mut dead = unit(0, Team::Party);
        dead.status = UnitStatus::Dead;
        dead.auras = vec![untimed("aura:a", AuraKind::Buff, 1)];
        let frames = shown(vec![dead]);
        assert!(frames.party_auras.is_empty());
        assert_eq!(ids(&frames.party[0].auras), ["aura:a"]);
        assert!(walk_frames(&[], 5).party_auras.is_empty());
    }

    // [PRES-047] issue #13: enemies keep their auras, even one every hero also carries.
    #[test]
    fn enemies_keep_their_auras() {
        let a = "aura:a";
        let mut hero = unit(0, Team::Party);
        hero.auras = vec![untimed(a, AuraKind::Buff, 1)];
        let mut enemy = unit(5, Team::Enemy);
        enemy.auras = vec![untimed(a, AuraKind::Buff, 1)];
        let frames = shown(vec![hero, enemy]);
        assert_eq!(ids(&frames.party_auras), [a]);
        assert!(frames.party[0].auras.is_empty());
        assert_eq!(ids(&frames.enemies[0].auras), [a]);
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
            .update(Some(&fight), 12, 0.0, db())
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
        assert_eq!(hp_text(shown), "7 | 7%");
        assert_eq!(HudModel::default().update(None, 12, 0.0, db()), None);
    }

    // [PRES-040] D10 of Phase 5: on the walk the party's frames say what the vitals view says, a member
    // carried dead reads Dead, the XP bar is the view's, and the frame has no cast or aura.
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
            abilities: Vec::new(),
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
        assert_eq!(hp_text(first), "210 | 70%");
        assert_eq!(hp_text(&frames.party[1]), "Dead");
        assert!(first.cast.is_none() && first.auras.is_empty());
        assert_eq!(first.xp, Some(0.25), "30 of 120");
    }

    // [PRES-140] issue #69: on the walk a party frame's abilities are the vitals', in learn order with
    // their qualities, so the hotbar stands between fights.
    #[test]
    fn the_walks_frames_carry_learned_abilities() {
        let learned = vec![
            ("ability:warrior.taunt".to_owned(), Rarity::Rare),
            ("ability:warrior.revenge".to_owned(), Rarity::Common),
        ];
        let member = MemberVitalsView {
            slot: 0,
            name: "Brann".to_owned(),
            level: 20,
            class: "class:warrior".to_owned(),
            hp: 300,
            hp_max: 300,
            resource: Some(Resource::Rage),
            resource_now: 0,
            resource_max: 1000,
            dead: false,
            xp: XpView { xp: 0, next: 100 },
            abilities: learned.clone(),
        };
        assert_eq!(walk_frames(&[member], 5).party[0].abilities, learned);
    }

    // [PRES-040] issue #3: a party frame's XP bar is the view's XP over the level's need, an enemy has
    // none, and a hero at the level cap (next 0) has none rather than a full bar (D4).
    #[test]
    fn a_capped_hero_has_no_xp_bar() {
        let mut hero = unit(0, Team::Party);
        hero.xp = Some(XpView { xp: 45, next: 60 });
        let mut capped = unit(1, Team::Party);
        capped.xp = Some(XpView { xp: 0, next: 0 });
        let frames = HudModel::default()
            .update(
                Some(&view(10, vec![hero, capped, unit(5, Team::Enemy)])),
                12,
                0.0,
                db(),
            )
            .expect("a fight");
        assert_eq!(frames.party[0].xp, Some(0.75));
        assert_eq!(frames.party[1].xp, None, "capped");
        assert_eq!(frames.enemies[0].xp, None, "an enemy");
        assert_eq!(xp_fraction(XpView { xp: 0, next: 0 }), None);
        assert_eq!(xp_fraction(XpView { xp: 0, next: 10 }), Some(0.0));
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
                .update(Some(&casting(10, ends)), tick, into, db())
                .expect("a fight")
                .party[0]
                .cast
                .as_ref()
                .expect("a cast")
                .fraction
        };
        let ends = 20 + length;
        let mut seen = HudModel::default();
        seen.update(Some(&view(10, vec![unit(0, Team::Party)])), 19, 0.0, db());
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
                .update(Some(&view(10, vec![holder.clone()])), tick, 0.0, db())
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
            .update(Some(&view(10, vec![holder.clone()])), 10, 0.0, db())
            .expect("a fight")
            .party[0]
            .auras[0]
            .remaining;
        let later = model
            .update(Some(&view(10, vec![holder])), 50, 0.7, db())
            .expect("a fight")
            .party[0]
            .auras[0]
            .remaining;
        assert_eq!(first, later);
    }

    fn sample(hp: u32, hp_max: u32, status: UnitStatus) -> UnitFrame {
        UnitFrame {
            unit: UnitId(0),
            team: Team::Party,
            name: "Brakka".to_owned(),
            level: 60,
            class: Some("class:warrior".to_owned()),
            portrait: None,
            spec: None,
            classification: None,
            kind: None,
            status,
            hp,
            hp_max,
            resource: None,
            resource_now: 0,
            resource_max: 0,
            xp: None,
            cast: None,
            auras: Vec::new(),
            abilities: Vec::new(),
        }
    }

    // [PRES-040] [PRES-047] Design A's figures: HP shortened as the meter does, and its percent.
    #[test]
    fn the_health_text_is_amount_and_percent() {
        assert_eq!(
            hp_text(&sample(4850, 4850, UnitStatus::Active)),
            "4.8K | 100%"
        );
        assert_eq!(
            hp_text(&sample(4213, 4850, UnitStatus::Active)),
            "4.2K | 87%"
        );
        assert_eq!(hp_text(&sample(0, 4850, UnitStatus::Dead)), "Dead");
        assert_eq!(hp_text(&sample(900, 4850, UnitStatus::Fled)), "Fled");
        assert_eq!(
            hp_text(&sample(1_234_567, 2_000_000, UnitStatus::Active)),
            "1.2M | 62%"
        );
        // Nearly whole is not whole, and a sliver is not nothing.
        assert_eq!(hp_percent(9_999, 10_000), 99);
        assert_eq!(hp_percent(1, 10_000), 1);
        assert_eq!(hp_percent(0, 10_000), 0);
        assert_eq!(hp_percent(5, 0), 0);
    }

    // [PRES-040] [PRES-047] A cast's seconds left come from its end and the screen's tick, never below 0.
    #[test]
    fn a_cast_counts_down_to_nothing() {
        let tps = TICKS_PER_SEC;
        let start = 100;
        let ends_at = start + 3 * tps;
        assert_eq!(cast_secs_left(ends_at, start, 0.0), 3.0);
        assert_eq!(cast_time_text(cast_secs_left(ends_at, start, 0.0)), "3.0");
        let middle = cast_secs_left(ends_at, start + tps + tps / 2, 0.0);
        assert!((middle - 1.5).abs() < 1e-4, "{middle}");
        assert_eq!(cast_time_text(middle), "1.5");
        assert_eq!(cast_secs_left(ends_at, ends_at + 2, 0.5), 0.0);
        assert_eq!(cast_time_text(0.0), "0.0");
        // The screen's way into a tick counts.
        assert!(cast_secs_left(ends_at, start, 0.5) < 3.0);
    }

    // [PRES-040] [PRES-047] An aura says its seconds only under a minute, rounded up.
    #[test]
    fn an_auras_seconds_show_under_a_minute() {
        let tps = TICKS_PER_SEC;
        let aura = |until: Option<u64>, clock: u64| AuraFrame {
            aura: "aura:renew".to_owned(),
            name: "Renew".to_owned(),
            icon: None,
            kind: AuraKind::Buff,
            stacks: 1,
            until,
            remaining: None,
            still: false,
            clock,
        };
        assert_eq!(aura_secs_text(&aura(Some(1000 + 60 * tps), 1000)), None);
        assert_eq!(aura_secs_text(&aura(Some(1000 + 90 * tps), 1000)), None);
        assert_eq!(
            aura_secs_text(&aura(Some(1000 + 59 * tps), 1000)).as_deref(),
            Some("59")
        );
        assert_eq!(
            aura_secs_text(&aura(Some(1000 + 59 * tps + 1), 1000)),
            None,
            "59 s and a tick rounds up to a minute, which is hidden"
        );
        assert_eq!(
            aura_secs_text(&aura(Some(1001), 1000)).as_deref(),
            Some("1")
        );
        assert_eq!(aura_secs_text(&aura(Some(1000), 1000)), None);
        assert_eq!(aura_secs_text(&aura(None, 1000)), None);
    }

    fn hero(id: u32, race: &str, gender: u8) -> CombatUnitView {
        let race_id = db()
            .table::<idle_content::id::kind::Race>()
            .key_str(race)
            .map(|key| db().get(key).display.race_id)
            .expect("the race");
        let mut hero = unit(id, Team::Party);
        hero.spawn.visual = UnitVisual::Character(idle_sim::events::CharacterLook {
            race_id,
            class: "class:priest".to_owned(),
            appearance: idle_sim::state::Appearance {
                gender,
                skin: 0,
                face: 0,
                hair_style: 0,
                hair_color: 0,
                facial_feature: 0,
            },
            gear: BTreeMap::new(),
        });
        hero
    }

    // [PRES-128] issue #36: a hero's frame carries the client portrait content names for their race
    // and gender; a creature's carries none.
    #[test]
    fn a_heros_frame_carries_their_race_portrait() {
        let frames = shown(vec![
            hero(0, "race:undead", 0),
            hero(1, "race:human", 1),
            unit(2, Team::Enemy),
        ]);
        assert_eq!(
            frames.party[0].portrait.as_deref(),
            Some("Interface/CharacterFrame/TemporaryPortrait-Male-Scourge.blp")
        );
        assert_eq!(
            frames.party[1].portrait.as_deref(),
            Some("Interface/CharacterFrame/TemporaryPortrait-Female-Human.blp")
        );
        assert_eq!(frames.enemies[0].portrait, None);
    }

    // [PRES-128] issue #41: a hero's frame carries their spec's icon (`SpecDef.icon`, from the
    // spawn's spec id) and its "<Spec> <Class>" line; a creature's carries none.
    #[test]
    fn a_heros_frame_carries_their_spec_icon() {
        let mut priest = hero(0, "race:undead", 0);
        priest.spawn.source = "spec:priest.holy".to_owned();
        let mut warrior = hero(1, "race:human", 1);
        warrior.spawn.source = "spec:warrior.protection".to_owned();
        let frames = shown(vec![priest, warrior, unit(2, Team::Enemy)]);
        assert_eq!(
            frames.party[0].spec,
            Some(SpecMark {
                icon: Some("Spell_Holy_GreaterHeal".to_owned()),
                line: "Holy Priest".to_owned(),
            })
        );
        let warrior = frames.party[1].spec.as_ref().expect("a spec mark");
        assert_eq!(warrior.icon.as_deref(), Some("INV_Shield_06"));
        assert_eq!(warrior.line, "Protection Warrior");
        assert_eq!(frames.enemies[0].spec, None);
    }

    // [PRES-128] issue #41: the walk's frames take each hero's spec mark from the run's party, by the
    // slot fights give them as a unit id.
    #[test]
    fn party_spec_icons_go_by_slot() {
        let member = |slot: u8, spec: &str| idle_sim::events::PartyMemberView {
            slot,
            hero: None,
            name: format!("Member {slot}"),
            race: "race:orc".to_owned(),
            spec: spec.to_owned(),
            level: 1,
            rarity: idle_content::common::Rarity::Common,
            look: idle_sim::events::CharacterLook {
                race_id: 2,
                class: "class:warrior".to_owned(),
                appearance: idle_sim::state::Appearance {
                    gender: 0,
                    skin: 0,
                    face: 0,
                    hair_style: 0,
                    hair_color: 0,
                    facial_feature: 0,
                },
                gear: BTreeMap::new(),
            },
        };
        let party = [
            member(0, "spec:warrior.protection"),
            member(3, "spec:priest.shadow"),
            member(4, "spec:nobody.nothing"),
        ];
        let specs = party_specs(&party, db());
        assert_eq!(specs.len(), 2, "an unknown spec has no mark");
        assert_eq!(specs[&UnitId(0)].icon.as_deref(), Some("INV_Shield_06"));
        assert_eq!(specs[&UnitId(3)].line, "Shadow Priest");
        assert_eq!(
            specs[&UnitId(3)].icon.as_deref(),
            Some("Spell_Shadow_ShadowWordPain")
        );
    }

    // [PRES-128] issue #36 D3 (a): a Native aura's time left reads as the client's
    // `SecondsToTimeAbbrev` writes it, white under a minute.
    #[test]
    fn a_native_aura_time_is_the_clients() {
        let at = |ticks: u64| {
            let mut aura = AuraFrame {
                aura: "aura:x".to_owned(),
                name: "X".to_owned(),
                icon: None,
                kind: AuraKind::Buff,
                stacks: 1,
                until: Some(1_000 + ticks),
                remaining: None,
                still: false,
                clock: 1_000,
            };
            let time = native_aura_time(&aura);
            aura.until = None;
            assert_eq!(native_aura_time(&aura), None);
            time
        };
        let t = TICKS_PER_SEC;
        assert_eq!(at(0), None);
        assert_eq!(at(t / 2), Some(("0 s".to_owned(), true)));
        assert_eq!(at(12 * t + t / 2), Some(("12 s".to_owned(), true)));
        assert_eq!(at(60 * t), Some(("60 s".to_owned(), true)));
        assert_eq!(at(60 * t + 1), Some(("2 m".to_owned(), false)));
        assert_eq!(at(180 * t), Some(("3 m".to_owned(), false)));
        assert_eq!(at(3_600 * t + 1), Some(("2 h".to_owned(), false)));
        assert_eq!(at(86_400 * t + 1), Some(("2 d".to_owned(), false)));
    }

    // [PRES-128] issue #36 D3 (a): a Native bar says `cur / max`, and a down unit's says so.
    #[test]
    fn a_native_bar_says_cur_of_max() {
        let mut frame = sample(40, 100, UnitStatus::Active);
        assert_eq!(
            native_bar_text(&frame, "40".into(), "100".into()),
            "40 / 100"
        );
        frame.status = UnitStatus::Dead;
        assert_eq!(native_bar_text(&frame, "0".into(), "100".into()), "Dead");
        frame.status = UnitStatus::Fled;
        assert_eq!(native_bar_text(&frame, "0".into(), "100".into()), "Fled");
    }
}
