//! The combat hotbar under each party frame (spec 10 §3.6, issue #68 D7 (a), `[PRES-140]`): a row of up
//! to five buttons (issue #69: twice issue #68's size), the hero's learned abilities in learn order, each its icon edged in its
//! quality's colour, with `ability_tooltip` (quality included) on hover.
//!
//! **Where each value comes from** (`[PRES-040]`, `[ARCH-040]`):
//!
//! - The buttons and their qualities are the frame's [`UnitFrame::abilities`], the party unit's
//!   `UnitSpawn.abilities` as the view of the tick on screen gives it, so a save loaded into a fight draws
//!   the same buttons.
//! - Each cooldown's end is the `ready_at` of the `CooldownStarted` that started it, kept in
//!   [`Cooldowns`] from the events dispatch lets out. A button cools from that event until `ready_at`,
//!   darkened by a sweep that shrinks as it comes ready and the whole seconds left on it, and shows
//!   nothing once ready. A `CombatStarted` forgets them all. A save loaded mid-fight has no cooldown on
//!   screen until each ability's next one starts.
//! - On the walk between fights the row stands too (issue #69), its buttons the walk's frame's
//!   abilities (the snapshot's `MemberVitalsView.abilities`), every one ready: [`cooldowns_for`].
//! - The ability being cast is lit: the frame's cast, from the view.
//! - Every button is shaded while the hero is `Dead` or `Fled`.
//! - A button pops and shakes when its hero's `CastStarted` or `AbilityUsed` for it is let out
//!   (issue #70, `[PRES-141]`): [`Pops`] keeps each one's age in real seconds and [`pop_at`] turns an
//!   age into a size and a wobble. Catch-up's last stage and a skip pop nothing.
//!
//! Catch-up's last stage and a skip let their events out as any frame does, so the row shows where they
//! end, with no flicker between. The row is drawn by [`draw_hotbar`] into the [`HotbarRow`] each party
//! frame builder leaves under its frame, at the side [`side`] gives for that frame's sizes: in Native
//! starting under the spec icon (issue #69 D2 (a)), in Flat under the cast slot. In Native the button's
//! rim is the client's action-button frame (`UI-Quickslot2`), in Flat a thin edge.
//!
//! Tags: PRES-040, PRES-140, PRES-141.

use std::collections::BTreeMap;

use bevy::prelude::*;
use idle_content::ContentDb;
use idle_content::common::Rarity;
use idle_content::id::AbilityId;
use idle_render::IconRef;
use idle_sim::EventKind;
use idle_sim::snapshot::UnitStatus;
use idle_sim::state::{TICKS_PER_SEC, UnitId};

use super::Hud;
use super::metrics::HudMetrics;
use super::model::UnitFrame;
use crate::player::Dispatch;
use crate::session::Content;
use crate::tooltips::ability_tooltip;
use crate::ui::{
    Part, PortraitSource, Skin, TipIcon, TipLine, TipTone, Tooltip, UiFonts, hud_text, portrait,
    theme,
};

/// The most buttons a row holds: a hero's learned abilities at most (spec 05 §5.3).
pub const HOTBAR_SLOTS: usize = 5;

/// Each party unit's cooldowns by ability, as the events have said them: the tick each is ready again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cooldowns {
    ready: BTreeMap<(UnitId, String), u64>,
}

impl Cooldowns {
    /// Take one event: a `CooldownStarted` sets its ability's end, a `CombatStarted` forgets them all.
    pub fn on_event(&mut self, kind: &EventKind) {
        match kind {
            EventKind::CombatStarted { .. } => self.ready.clear(),
            EventKind::CooldownStarted {
                unit,
                ability,
                ready_at,
            } => {
                self.ready.insert((*unit, ability.clone()), ready_at.0);
            }
            _ => {}
        }
    }

    /// The tick `unit`'s `ability` is ready again, if the events have started a cooldown on it.
    pub fn ready_at(&self, unit: UnitId, ability: &str) -> Option<u64> {
        self.ready.get(&(unit, ability.to_owned())).copied()
    }

    pub fn clear(&mut self) {
        self.ready.clear();
    }
}

/// A button's pop as drawn: its size (1 at rest) and its wobble in radians about its centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pop {
    pub scale: f32,
    pub angle: f32,
}

/// The pop `age` real seconds after a use (`[PRES-141]`): it grows to [`theme::HOTBAR_POP_SCALE`] over
/// the first [`theme::HOTBAR_POP_RISE`] of [`theme::HOTBAR_POP_SECS`] and settles back by its end, while
/// wobbling in dying swings. `None` before it starts, once it is over, or for an age that is not a number.
pub fn pop_at(age: f32) -> Option<Pop> {
    if !age.is_finite() || age < 0.0 || age >= theme::HOTBAR_POP_SECS {
        return None;
    }
    let t = age / theme::HOTBAR_POP_SECS;
    let rise = theme::HOTBAR_POP_RISE;
    let ease_out = |u: f32| 1.0 - (1.0 - u.clamp(0.0, 1.0)).powi(2);
    let grown = if t < rise {
        ease_out(t / rise)
    } else {
        1.0 - ease_out((t - rise) / (1.0 - rise))
    };
    let scale = 1.0 + (theme::HOTBAR_POP_SCALE - 1.0) * grown;
    let angle = theme::HOTBAR_SHAKE_DEG.to_radians()
        * (1.0 - t)
        * (std::f32::consts::TAU * theme::HOTBAR_SHAKE_SWINGS * t).sin();
    Some(Pop { scale, angle })
}

/// The pops running, by unit and ability: each one's age in real seconds since its last use
/// (`[PRES-141]`). Every unit's uses are kept; only a party hero's buttons draw them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pops {
    age: BTreeMap<(UnitId, String), f32>,
}

impl Pops {
    /// Take one event: a `CastStarted` or `AbilityUsed` (re)starts its ability's pop, or with `cut`
    /// (catch-up's last stage, a skip) ends any running; a `CombatStarted` ends them all.
    pub fn on_event(&mut self, kind: &EventKind, cut: bool) {
        match kind {
            EventKind::CombatStarted { .. } => self.age.clear(),
            EventKind::CastStarted { unit, ability, .. }
            | EventKind::AbilityUsed { unit, ability, .. } => {
                let key = (*unit, ability.clone());
                if cut {
                    self.age.remove(&key);
                } else {
                    self.age.insert(key, 0.0);
                }
            }
            _ => {}
        }
    }

    /// Age every pop by `dt_secs` real seconds and drop the ones over.
    pub fn advance(&mut self, dt_secs: f32) {
        let dt = if dt_secs.is_finite() && dt_secs > 0.0 {
            dt_secs
        } else {
            0.0
        };
        self.age.retain(|_, age| {
            *age += dt;
            *age < theme::HOTBAR_POP_SECS
        });
    }

    /// `unit`'s `ability`'s pop now, if one is running.
    pub fn pop(&self, unit: UnitId, ability: &str) -> Option<Pop> {
        self.age
            .get(&(unit, ability.to_owned()))
            .and_then(|&age| pop_at(age))
    }

    pub fn clear(&mut self) {
        self.age.clear();
    }
}

/// One button as of the tick on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct HotSlot {
    pub ability: String,
    pub name: String,
    /// The ability's `AbilityDef.icon`; `None` for an ability content does not have.
    pub icon: Option<String>,
    pub quality: Rarity,
    /// Cooling until this tick; `None` when ready.
    pub ready_at: Option<u64>,
    /// How much of the cooldown is left, 0 to 1: the sweep's height. 0 when ready.
    pub cooling: f32,
    /// The whole seconds left, rounded up; empty when ready.
    pub secs: String,
    /// The unit is casting it now.
    pub casting: bool,
    /// The unit is `Dead` or `Fled`.
    pub down: bool,
}

/// The cooldowns a row is drawn with: the events' in a fight; on the walk none, so every button is ready
/// there and nothing from the last fight lingers (each fight's units start with none; issue #69).
pub fn cooldowns_for(walk: bool, cooldowns: &Cooldowns) -> &Cooldowns {
    static NONE: Cooldowns = Cooldowns {
        ready: BTreeMap::new(),
    };
    if walk { &NONE } else { cooldowns }
}

/// `frame`'s buttons at `tick`, the screen `into` (0 to 1) of the way to the next: one per learned
/// ability in learn order, at most [`HOTBAR_SLOTS`]. None for an enemy.
pub fn slots(
    frame: &UnitFrame,
    cooldowns: &Cooldowns,
    tick: u64,
    into: f32,
    content: &ContentDb,
) -> Vec<HotSlot> {
    let down = matches!(frame.status, UnitStatus::Dead | UnitStatus::Fled);
    let now = tick as f32 + into.clamp(0.0, 1.0);
    frame
        .abilities
        .iter()
        .take(HOTBAR_SLOTS)
        .map(|(ability, quality)| {
            let def = AbilityId::new(ability)
                .ok()
                .and_then(|id| content.by_id(&id));
            let ready_at = cooldowns
                .ready_at(frame.unit, ability)
                .filter(|&ready| ready > tick);
            let (cooling, secs) = ready_at.map_or((0.0, String::new()), |ready| {
                let left = (ready as f32 - now).max(0.0);
                let length = def.map_or(0, |d| d.cooldown_ticks) as f32;
                let cooling = if length > 0.0 {
                    (left / length).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let secs = (ready - tick).div_ceil(TICKS_PER_SEC);
                (cooling, secs.to_string())
            });
            HotSlot {
                ability: ability.clone(),
                name: def.map_or_else(|| ability.clone(), |d| d.name.clone()),
                icon: def.map(|d| d.icon.clone()),
                quality: *quality,
                ready_at,
                cooling,
                secs,
                casting: frame.cast.as_ref().is_some_and(|c| &c.ability == ability),
                down,
            }
        })
        .collect()
}

/// A party frame's hotbar button side at `metrics` (its side's fitted sizes): the theme's
/// [`HudMetrics::hotbar_icon`] times the party scale.
pub fn side(metrics: &HudMetrics) -> f32 {
    (metrics.hotbar_icon * metrics.party_scale).round()
}

/// The gap a party frame keeps between its frame and its row at `metrics`.
pub fn above(metrics: &HudMetrics) -> f32 {
    (theme::HUD_HOTBAR_ABOVE * metrics.party_scale).round()
}

/// The gap between a row's buttons at `metrics`.
pub fn gap(metrics: &HudMetrics) -> f32 {
    (theme::HUD_HOTBAR_GAP * metrics.party_scale)
        .round()
        .max(1.0)
}

/// Where a party frame's buttons go: a row of its own under the frame, in both themes (issue #69
/// D1 (b)), there on the walk as in a fight so the frame stands as tall in both.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct HotbarRow {
    pub unit: UnitId,
    pub native: bool,
    pub side: f32,
    /// The abilities and qualities its buttons were made for.
    pub built: Vec<(String, Rarity)>,
}

/// The row's node: buttons `side` square `gap` apart, `inset` from its parent's left and `above` under
/// what is over it.
pub fn row(
    unit: UnitId,
    native: bool,
    side: f32,
    (gap, inset, above): (f32, f32, f32),
) -> impl Bundle {
    (
        HotbarRow {
            unit,
            native,
            side,
            built: Vec::new(),
        },
        Node {
            flex_direction: FlexDirection::Row,
            column_gap: px(gap),
            margin: UiRect {
                left: px(inset),
                top: px(above),
                ..default()
            },
            height: px(side),
            flex_shrink: 0.0,
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// A button, by its place in its row.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotbarButton {
    pub unit: UnitId,
    pub index: usize,
}

/// A button's cooldown sweep: its height is the share of the cooldown left.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotbarSweep;

/// A button's shade while its hero is down.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotbarDown;

/// A button's seconds left.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotbarSecs;

/// Over the whole button, an edge `edge` wide, at `z`, never in the pointer's way.
fn cover(z: i32, edge: f32) -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            right: px(0),
            bottom: px(0),
            border: UiRect::all(px(edge)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        ZIndex(z),
        Pickable::IGNORE,
    )
}

#[allow(clippy::too_many_arguments, reason = "what a button is built from")]
fn spawn_button(
    commands: &mut Commands,
    fonts: &UiFonts,
    row: Entity,
    unit: UnitId,
    index: usize,
    slot: &HotSlot,
    tip: Vec<TipLine>,
    (native, side): (bool, f32),
) {
    let inset = (side * theme::SLOT_FRAME_PAD).round();
    let edge = (side * theme::ITEM_SLOT_QUALITY_EDGE).round().max(1.0);
    let mut button = commands.spawn((
        ChildOf(row),
        HotbarButton { unit, index },
        Node {
            width: px(side),
            height: px(side),
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(theme::SLOT),
        Outline::new(px(0), px(0), theme::TRANSPARENT),
        UiTransform::IDENTITY,
        ZIndex(0),
        Tooltip(tip),
    ));
    if let Some(icon) = &slot.icon {
        button.insert(TipIcon(IconRef(icon.clone())));
    }
    let button = button.id();
    if let Some(icon) = &slot.icon {
        commands.spawn((
            ChildOf(button),
            portrait(
                PortraitSource::Icon(IconRef(icon.clone())),
                side - 2.0 * inset,
            ),
            Pickable::IGNORE,
        ));
    }
    let mut rim = commands.spawn((
        ChildOf(button),
        cover(1, theme::HUD_EDGE_WIDTH),
        BorderColor::all(theme::BORDER),
    ));
    if native {
        rim.insert(Skin::Art(Part::SlotFrame));
    }
    commands.spawn((
        ChildOf(button),
        cover(1, edge),
        BorderColor::all(theme::rarity_colour(slot.quality)),
    ));
    commands.spawn((
        ChildOf(button),
        HotbarSweep,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            bottom: px(0),
            height: percent(slot.cooling * 100.0),
            ..default()
        },
        BackgroundColor(theme::HOTBAR_SHADE),
        ZIndex(2),
        Pickable::IGNORE,
    ));
    commands.spawn((
        ChildOf(button),
        HotbarDown,
        cover(3, 0.0),
        BackgroundColor(theme::HOTBAR_DOWN),
        if slot.down {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        },
    ));
    let secs = commands.spawn((ChildOf(button), cover(4, 0.0))).id();
    commands.spawn((
        ChildOf(secs),
        HotbarSecs,
        hud_text(
            fonts,
            slot.secs.clone(),
            theme::FONT_HUD_SMALL,
            theme::HUD_TEXT,
        ),
    ));
}

/// The tooltip lines of `slot`'s ability.
fn tip(content: &ContentDb, slot: &HotSlot) -> Vec<TipLine> {
    AbilityId::new(&slot.ability)
        .ok()
        .and_then(|id| content.by_id(&id))
        .map_or_else(
            || vec![TipLine::new(slot.ability.clone(), TipTone::Dim)],
            |def| ability_tooltip(content, def, Some(slot.quality)),
        )
}

/// Takes the cooldowns and uses dispatch let out this frame, and ages the pops by this frame's real
/// time (issue #70 D2 (a), `[PRES-141]`). Before [`super::update_hud`].
pub(crate) fn take_hotbar(dispatch: Res<Dispatch>, time: Res<Time<Real>>, mut hud: ResMut<Hud>) {
    let cut = dispatch.cut_animations;
    for event in dispatch.released() {
        hud.cooldowns.on_event(&event.kind);
        hud.pops.on_event(&event.kind, cut);
    }
    hud.pops.advance(time.delta_secs());
}

/// Each party frame's row: its buttons made again when its abilities change (a new fight's frames are
/// new rows), and every frame each button's sweep, seconds, light and shade set where they moved
/// (`[PRES-100]`). After [`super::draw_hud`], which makes the rows.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn draw_hotbar(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    content: Res<Content>,
    hud: Res<Hud>,
    mut rows: Query<(Entity, &mut HotbarRow)>,
    mut buttons: Query<(
        &HotbarButton,
        &mut Outline,
        &mut UiTransform,
        &mut ZIndex,
        &Children,
    )>,
    mut sweeps: Query<&mut Node, With<HotbarSweep>>,
    mut downs: Query<&mut Visibility, With<HotbarDown>>,
    mut secs: Query<&mut Text, With<HotbarSecs>>,
    holders: Query<&Children, Without<HotbarButton>>,
) {
    let Some(shown) = hud.shown() else {
        return;
    };
    let content = &content.0;
    let frames: BTreeMap<UnitId, &UnitFrame> = shown
        .party
        .iter()
        .map(|frame| (frame.unit, frame))
        .collect();
    let mut now: BTreeMap<UnitId, Vec<HotSlot>> = BTreeMap::new();
    for (row, mut bar) in &mut rows {
        let Some(frame) = frames.get(&bar.unit) else {
            continue;
        };
        let cooldowns = cooldowns_for(shown.walk, &hud.cooldowns);
        let slots = slots(frame, cooldowns, shown.tick, hud.into, content);
        let wanted: Vec<(String, Rarity)> =
            frame.abilities.iter().take(HOTBAR_SLOTS).cloned().collect();
        if bar.built != wanted {
            commands.entity(row).despawn_related::<Children>();
            for (index, slot) in slots.iter().enumerate() {
                spawn_button(
                    &mut commands,
                    &fonts,
                    row,
                    bar.unit,
                    index,
                    slot,
                    tip(content, slot),
                    (bar.native, bar.side),
                );
            }
            bar.built = wanted;
        }
        now.insert(bar.unit, slots);
    }
    for (button, mut outline, mut transform, mut z, children) in &mut buttons {
        let Some(slot) = now
            .get(&button.unit)
            .and_then(|slots| slots.get(button.index))
        else {
            continue;
        };
        let lit = if slot.casting && !slot.down {
            Outline::new(px(theme::HOTBAR_LIT_EDGE), px(0), theme::PARTY_GOLD)
        } else {
            Outline::new(px(0), px(0), theme::TRANSPARENT)
        };
        if *outline != lit {
            *outline = lit;
        }
        // The pop is a transform about the button's centre, so the row's layout never moves; a popped
        // button draws over its neighbours (`[PRES-141]`).
        let pop = if slot.down || shown.walk {
            None
        } else {
            hud.pops.pop(button.unit, &slot.ability)
        };
        let popped = pop.map_or(UiTransform::IDENTITY, |p| UiTransform {
            scale: Vec2::splat(p.scale),
            rotation: Rot2::radians(p.angle),
            ..UiTransform::IDENTITY
        });
        if *transform != popped {
            *transform = popped;
        }
        z.set_if_neq(ZIndex(i32::from(pop.is_some())));
        for &part in children {
            if let Ok(mut node) = sweeps.get_mut(part) {
                let height = percent(slot.cooling * 100.0);
                if node.height != height {
                    node.height = height;
                }
            }
            if let Ok(mut shade) = downs.get_mut(part) {
                shade.set_if_neq(if slot.down {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
            if let Ok(inner) = holders.get(part) {
                for &text in inner {
                    if let Ok(mut words) = secs.get_mut(text)
                        && words.0 != slot.secs
                    {
                        words.0 = slot.secs.clone();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Arc, OnceLock};

    use idle_sim::snapshot::{CombatUnitView, CombatView};
    use idle_sim::state::{Team, Tick};

    use super::*;
    use crate::hud::model::HudModel;

    fn db() -> &'static Arc<ContentDb> {
        static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
        DB.get_or_init(|| {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
            Arc::new(idle_content::load_dir(path).expect("the base pack"))
        })
    }

    const TAUNT: &str = "ability:warrior.taunt";
    const SUNDER: &str = "ability:warrior.sunder_armor";
    const REVENGE: &str = "ability:warrior.revenge";

    /// A protection warrior's frame as the HUD model makes it from a view whose spawn lists three
    /// learned abilities.
    fn frame(status: UnitStatus) -> UnitFrame {
        let spawn = idle_sim::events::UnitSpawn {
            unit: UnitId(0),
            team: Team::Party,
            row: idle_content::run::Row::Front,
            index: 0,
            source: "spec:warrior.protection".to_owned(),
            name: "Brann".to_owned(),
            visual: idle_sim::events::UnitVisual::Character(Default::default()),
            level: 30,
            hp: if status == UnitStatus::Dead { 0 } else { 100 },
            hp_max: 100,
            resource: None,
            resource_now: 0,
            resource_max: 0,
            abilities: vec![
                (SUNDER.to_owned(), Rarity::Common),
                (TAUNT.to_owned(), Rarity::Rare),
                (REVENGE.to_owned(), Rarity::Uncommon),
            ],
        };
        let view = CombatView {
            pack: None,
            started: Tick(100),
            atb_full: 1000,
            units: vec![CombatUnitView {
                spawn,
                status,
                atb: 0,
                cast: None,
                xp: None,
                auras: Vec::new(),
            }],
        };
        let frames = HudModel::default()
            .update(Some(&view), 120, 0.0, db())
            .expect("a fight");
        frames.party[0].clone()
    }

    fn cooling(ready_at: u64) -> Cooldowns {
        let mut cooldowns = Cooldowns::default();
        cooldowns.on_event(&EventKind::CooldownStarted {
            unit: UnitId(0),
            ability: TAUNT.to_owned(),
            ready_at: Tick(ready_at),
        });
        cooldowns
    }

    // [PRES-140] After a `UnitSpawn` with three learned abilities and a `CooldownStarted` for one of
    // them, the row has three buttons in learn order with their qualities, and that one alone cools
    // until its `ready_at`, showing nothing once ready.
    #[test]
    fn three_slots_and_the_cooling_one_until_ready() {
        let db = db();
        let frame = frame(UnitStatus::Active);
        let taunt = db
            .by_id(&AbilityId::new(TAUNT).unwrap())
            .expect("Taunt in base");
        assert!(taunt.cooldown_ticks > 0, "Taunt has a cooldown");
        let ready_at = 120 + u64::from(taunt.cooldown_ticks);
        let cooldowns = cooling(ready_at);

        let at = |tick| slots(&frame, &cooldowns, tick, 0.0, db);
        let now = at(120);
        let order: Vec<_> = now
            .iter()
            .map(|s| (s.ability.as_str(), s.quality))
            .collect();
        assert_eq!(
            order,
            [
                (SUNDER, Rarity::Common),
                (TAUNT, Rarity::Rare),
                (REVENGE, Rarity::Uncommon)
            ]
        );
        assert_eq!(now[1].ready_at, Some(ready_at));
        assert!((now[1].cooling - 1.0).abs() < 1e-6, "{}", now[1].cooling);
        assert!(!now[1].secs.is_empty());
        for other in [&now[0], &now[2]] {
            assert_eq!(other.ready_at, None, "{}", other.ability);
            assert_eq!(other.cooling, 0.0);
            assert!(other.secs.is_empty());
        }

        let half = at(120 + u64::from(taunt.cooldown_ticks) / 2);
        assert!(
            half[1].cooling > 0.0 && half[1].cooling < 1.0,
            "{}",
            half[1].cooling
        );
        let last = at(ready_at - 1);
        assert_eq!(last[1].secs, "1");
        let ready = at(ready_at);
        assert_eq!(ready[1].ready_at, None);
        assert_eq!(ready[1].cooling, 0.0);
        assert!(ready[1].secs.is_empty());
    }

    // [PRES-140] A new fight forgets the last one's cooldowns; a down hero's buttons are all shaded.
    #[test]
    fn a_new_fight_forgets_cooldowns_and_the_dead_are_shaded() {
        let db = db();
        let mut cooldowns = cooling(10_000);
        assert!(
            slots(&frame(UnitStatus::Active), &cooldowns, 120, 0.0, db)[1]
                .ready_at
                .is_some()
        );
        cooldowns.on_event(&EventKind::CombatStarted {
            pack: String::new(),
            units: Vec::new(),
            prepare: false,
        });
        assert_eq!(cooldowns, Cooldowns::default());
        let dead = slots(&frame(UnitStatus::Dead), &cooldowns, 120, 0.0, db);
        assert_eq!(dead.len(), 3);
        assert!(dead.iter().all(|s| s.down));
    }

    // [PRES-140] issue #69: on the walk every button is ready, whatever cooldown the last fight left;
    // in a fight the events' cooldowns hold.
    #[test]
    fn the_walk_shows_every_button_ready() {
        let db = db();
        let frame = frame(UnitStatus::Active);
        let cooldowns = cooling(10_000);
        let walk = slots(&frame, cooldowns_for(true, &cooldowns), 120, 0.0, db);
        assert_eq!(walk.len(), 3);
        for slot in &walk {
            assert_eq!(slot.ready_at, None, "{}", slot.ability);
            assert_eq!(slot.cooling, 0.0);
            assert!(slot.secs.is_empty());
        }
        let fight = slots(&frame, cooldowns_for(false, &cooldowns), 120, 0.0, db);
        assert_eq!(fight[1].ready_at, Some(10_000));
    }

    // [PRES-140] Each button's tooltip is the ability's at its quality.
    #[test]
    fn the_tooltip_names_the_quality() {
        let db = db();
        let slots = slots(
            &frame(UnitStatus::Active),
            &Cooldowns::default(),
            120,
            0.0,
            db,
        );
        let lines: Vec<String> = tip(db, &slots[1]).iter().map(|l| l.text.clone()).collect();
        assert!(lines.iter().any(|l| l.contains("Rare")), "{lines:?}");
    }
    fn used(ability: &str) -> EventKind {
        EventKind::AbilityUsed {
            unit: UnitId(0),
            ability: ability.to_owned(),
            targets: Vec::new(),
        }
    }

    // [PRES-141] A pop grows to its peak, settles back and wobbles both ways, all within its time.
    #[test]
    fn pop_grows_then_settles_within_its_time() {
        let start = pop_at(0.0).expect("a pop at 0");
        assert!(
            (start.scale - 1.0).abs() < 1e-6 && start.angle.abs() < 1e-6,
            "{start:?}"
        );
        let peak = pop_at(theme::HOTBAR_POP_RISE * theme::HOTBAR_POP_SECS).expect("the peak");
        assert!(
            (peak.scale - theme::HOTBAR_POP_SCALE).abs() < 1e-4,
            "{peak:?}"
        );
        let max_angle = theme::HOTBAR_SHAKE_DEG.to_radians();
        let mut signs = Vec::new();
        for i in 0..100 {
            let age = theme::HOTBAR_POP_SECS * i as f32 / 100.0;
            let pop = pop_at(age).expect("within its time");
            assert!(
                (1.0 - 1e-6..=theme::HOTBAR_POP_SCALE + 1e-6).contains(&pop.scale),
                "{age}: {pop:?}"
            );
            assert!(pop.angle.abs() <= max_angle + 1e-6, "{age}: {pop:?}");
            if pop.angle.abs() > 1e-4 {
                let sign = pop.angle > 0.0;
                if signs.last() != Some(&sign) {
                    signs.push(sign);
                }
            }
        }
        assert!(
            signs.len() >= 3,
            "a shake changes sign at least twice: {signs:?}"
        );
        assert_eq!(pop_at(theme::HOTBAR_POP_SECS), None);
        assert_eq!(pop_at(-0.1), None);
        assert_eq!(pop_at(f32::NAN), None);
    }

    // [PRES-141] A use or a cast start pops its own button only, a new use restarts it, it ends in its
    // time, and a new fight ends them all.
    #[test]
    fn use_and_cast_start_pop_and_a_new_fight_clears() {
        let mut pops = Pops::default();
        pops.on_event(&used(TAUNT), false);
        assert!(pops.pop(UnitId(0), TAUNT).is_some());
        assert_eq!(pops.pop(UnitId(0), SUNDER), None);
        assert_eq!(pops.pop(UnitId(1), TAUNT), None);
        pops.advance(theme::HOTBAR_POP_SECS);
        assert_eq!(pops.pop(UnitId(0), TAUNT), None);

        pops.on_event(
            &EventKind::CastStarted {
                unit: UnitId(0),
                ability: REVENGE.to_owned(),
                targets: Vec::new(),
                ends_at: Tick(20),
            },
            false,
        );
        assert!(pops.pop(UnitId(0), REVENGE).is_some());

        pops.on_event(&used(TAUNT), false);
        pops.advance(theme::HOTBAR_POP_SECS * 0.5);
        pops.on_event(&used(TAUNT), false);
        assert_eq!(
            pops.pop(UnitId(0), TAUNT),
            pop_at(0.0),
            "a new use restarts the pop"
        );

        pops.on_event(
            &EventKind::CombatStarted {
                pack: String::new(),
                units: Vec::new(),
                prepare: false,
            },
            false,
        );
        assert_eq!(pops, Pops::default());
    }

    // [PRES-141] Catch-up's last stage and a skip pop nothing, and end a pop already running.
    #[test]
    fn cut_pops_nothing() {
        let mut pops = Pops::default();
        pops.on_event(&used(TAUNT), true);
        assert_eq!(pops.pop(UnitId(0), TAUNT), None);
        pops.on_event(&used(SUNDER), false);
        assert!(pops.pop(UnitId(0), SUNDER).is_some());
        pops.on_event(&used(SUNDER), true);
        assert_eq!(pops.pop(UnitId(0), SUNDER), None);
        assert_eq!(pops, Pops::default());
    }
}
