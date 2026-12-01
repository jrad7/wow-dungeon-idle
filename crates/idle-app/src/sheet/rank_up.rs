//! The rank-up celebration on the paper doll (issue #71 D6 (a), spec 10 §3.7, `[PRES-143]`).
//!
//! When dispatch lets out an `ItemRanked` whose `rank` is above its `rank_before` (a *Merge* that
//! crossed a rank), [`Celebration`] starts one for that hero's item, timed in real seconds for
//! [`theme::RANK_UP_SECS`]. While it runs and the Heroes tab's Character page shows that hero:
//!
//! - the worn item's slot pops ([`rank_up_pop`]: issue #70's curve, bigger and slower);
//! - a purple ring bursts out of the slot and fades ([`ring_at`]);
//! - a large "+N" in the item's quality colour, "Rank up!" under it, rises over the doll and fades
//!   ([`words_at`]).
//!
//! A merge that does not cross a rank starts nothing: the header's rank bar shows the new progress.
//! A later rank-up replaces a running one. Where the item is worn is read from the snapshot each frame,
//! so a rebuild of the sheet (which a merge causes) keeps the celebration going on the new slot.
//!
//! Tags: PRES-143.

use bevy::prelude::*;
use idle_content::progression::Quality;
use idle_sim::EventKind;
use idle_sim::state::{HeroId, ItemInstanceId};

use super::{DollArea, DollSlot, SheetButton, SheetPage};
use crate::hub::{HubTab, SheetHero};
use crate::player::Dispatch;
use crate::session::Session;
use crate::ui::{Pop, PopShape, UiFonts, pop_curve, theme};

/// The rank-up's pop of the slot.
const RANK_UP_POP: PopShape = PopShape {
    secs: theme::RANK_UP_POP_SECS,
    rise: theme::RANK_UP_POP_RISE,
    scale: theme::RANK_UP_POP_SCALE,
    shake_deg: theme::RANK_UP_SHAKE_DEG,
    swings: theme::RANK_UP_SHAKE_SWINGS,
};

/// A running celebration: whose item, the rank it reached, and its age in real seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RankUp {
    pub hero: HeroId,
    pub item: ItemInstanceId,
    pub rank: u16,
    pub age: f32,
}

/// The celebration running, if any (`[PRES-143]`).
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Celebration(Option<RankUp>);

impl Celebration {
    /// Take one event: an `ItemRanked` that crossed a rank starts (or restarts) the celebration.
    pub fn on_event(&mut self, kind: &EventKind) {
        if let EventKind::ItemRanked {
            hero,
            item,
            rank_before,
            rank,
            ..
        } = kind
            && rank > rank_before
        {
            self.0 = Some(RankUp {
                hero: *hero,
                item: *item,
                rank: *rank,
                age: 0.0,
            });
        }
    }

    /// Age it by `dt_secs` real seconds, ending it after [`theme::RANK_UP_SECS`].
    pub fn advance(&mut self, dt_secs: f32) {
        let dt = if dt_secs.is_finite() && dt_secs > 0.0 {
            dt_secs
        } else {
            0.0
        };
        if let Some(running) = &mut self.0 {
            running.age += dt;
            if running.age >= theme::RANK_UP_SECS {
                self.0 = None;
            }
        }
    }

    pub fn running(&self) -> Option<&RankUp> {
        self.0.as_ref()
    }
}

/// The slot's pop `age` real seconds in; `None` once it has settled.
pub fn rank_up_pop(age: f32) -> Option<Pop> {
    pop_curve(age, RANK_UP_POP)
}

/// The purple ring `age` real seconds in: its size against the slot's and its opacity, 0 to 1. `None`
/// once it has faded.
pub fn ring_at(age: f32) -> Option<(f32, f32)> {
    if !age.is_finite() || age < 0.0 || age >= theme::RANK_UP_RING_SECS {
        return None;
    }
    let t = age / theme::RANK_UP_RING_SECS;
    let out = 1.0 - (1.0 - t).powi(2);
    Some((1.0 + (theme::RANK_UP_RING_SCALE - 1.0) * out, 1.0 - t))
}

/// The "+N" / "Rank up!" words `age` real seconds in: how far they have risen in pixels, and their
/// opacity, 0 to 1. `None` once the celebration is over.
pub fn words_at(age: f32) -> Option<(f32, f32)> {
    if !age.is_finite() || age < 0.0 || age >= theme::RANK_UP_SECS {
        return None;
    }
    let t = age / theme::RANK_UP_SECS;
    let rise = theme::RANK_UP_WORDS_RISE * (1.0 - (1.0 - t).powi(2));
    let alpha = if t < theme::RANK_UP_WORDS_FADE_IN {
        t / theme::RANK_UP_WORDS_FADE_IN
    } else if t > 1.0 - theme::RANK_UP_WORDS_FADE_OUT {
        (1.0 - t) / theme::RANK_UP_WORDS_FADE_OUT
    } else {
        1.0
    };
    Some((rise, alpha.clamp(0.0, 1.0)))
}

/// The ring over the popping slot, made again each frame it shows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RankUpRing;

/// The "+N" / "Rank up!" words over the doll, made again each frame they show.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RankUpWords;

/// Takes the rank-ups dispatch let out this frame and ages the celebration by this frame's real time.
/// After `player::advance_sim`, before the ticker drains what it let out.
pub(crate) fn take_rank_ups(
    dispatch: Res<Dispatch>,
    time: Res<Time<Real>>,
    mut celebration: ResMut<Celebration>,
) {
    celebration.advance(time.delta_secs());
    for event in dispatch.released() {
        celebration.on_event(&event.kind);
    }
}

/// Draws the celebration on the paper doll: the slot's pop, the ring and the words; and puts every
/// other slot at rest. After the sheet is built.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
#[allow(clippy::type_complexity, reason = "a system's queries")]
pub(crate) fn draw_rank_up(
    mut commands: Commands,
    fonts: Res<UiFonts>,
    celebration: Res<Celebration>,
    mut session: ResMut<Session>,
    tab: Res<HubTab>,
    page: Res<SheetPage>,
    shown: Res<SheetHero>,
    mut slots: Query<(Entity, &SheetButton, &mut UiTransform), With<DollSlot>>,
    areas: Query<Entity, With<DollArea>>,
    old: Query<Entity, Or<(With<RankUpRing>, With<RankUpWords>)>>,
) {
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let at = celebration
        .running()
        .filter(|_| *tab == HubTab::Heroes && *page == SheetPage::Character)
        .filter(|r| shown.0 == Some(r.hero))
        .and_then(|r| {
            let view = session.view();
            let hero = view.roster.iter().find(|h| h.id == r.hero)?;
            let worn = hero.equipment.iter().find(|e| e.item.id == r.item)?;
            Some((*r, worn.slot, worn.item.quality.unwrap_or(Quality::Common)))
        });
    for (entity, meaning, mut transform) in &mut slots {
        let pop = at
            .filter(|(_, slot, _)| *meaning == SheetButton::Slot(*slot))
            .and_then(|(r, ..)| rank_up_pop(r.age));
        let wanted = pop.map_or(UiTransform::IDENTITY, |p| UiTransform {
            scale: Vec2::splat(p.scale),
            rotation: Rot2::radians(p.angle),
            ..UiTransform::IDENTITY
        });
        transform.set_if_neq(wanted);
        let Some((r, slot, _)) = at else { continue };
        if *meaning != SheetButton::Slot(slot) {
            continue;
        }
        if let Some((size, alpha)) = ring_at(r.age) {
            commands.spawn((
                ChildOf(entity),
                RankUpRing,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    top: px(0),
                    bottom: px(0),
                    border: UiRect::all(px(theme::RANK_UP_RING_EDGE)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BorderColor::all(theme::RANK_UP_COLOUR.with_alpha(alpha)),
                UiTransform {
                    scale: Vec2::splat(size),
                    ..UiTransform::IDENTITY
                },
                ZIndex(5),
                Pickable::IGNORE,
            ));
        }
    }
    let Some((r, _, quality)) = at else {
        return;
    };
    let (Some((rise, alpha)), Some(area)) = (words_at(r.age), areas.iter().next()) else {
        return;
    };
    commands.spawn((
        ChildOf(area),
        RankUpWords,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            top: percent(30),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            ..default()
        },
        UiTransform {
            translation: Val2::px(0.0, -rise),
            ..UiTransform::IDENTITY
        },
        ZIndex(10),
        Pickable::IGNORE,
        children![
            theme::text(
                &fonts,
                format!("+{}", r.rank),
                theme::FONT_REWARD_TITLE,
                theme::quality_colour(quality).with_alpha(alpha),
            ),
            theme::text(
                &fonts,
                "Rank up!",
                theme::FONT_HEADING,
                theme::RANK_UP_COLOUR.with_alpha(alpha),
            ),
        ],
    ));
}

/// The worn item's rank bar in the Inventory window's header (`[PRES-143]`): its item.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MergeBar(pub ItemInstanceId);

/// The last fill a header rank bar showed, and for which item, so the bar a merge's rebuild makes
/// slides up from it rather than appearing full.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct LastFill(Option<(ItemInstanceId, f32)>);

/// A new header rank bar for the item the last one showed starts at the old fill and slides to its
/// own; a rank-up's bar (its fill lower) starts empty instead. After the sheet is built.
pub(crate) fn fill_merge_bar(
    mut last: ResMut<LastFill>,
    mut bars: Query<(Ref<MergeBar>, &mut crate::ui::Bar)>,
) {
    for (made, mut bar) in &mut bars {
        let item = made.0;
        let target = bar.target();
        if made.is_added()
            && let Some((was, old)) = last.0
            && was == item
            && (old - target).abs() > f32::EPSILON
        {
            bar.snap(if old < target { old } else { 0.0 });
            bar.set(target);
        }
        last.0 = Some((item, target));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranked(rank_before: u16, rank: u16) -> EventKind {
        EventKind::ItemRanked {
            hero: HeroId(1),
            item: ItemInstanceId(9),
            merged: 25,
            rank_before,
            rank,
            consumed: vec![ItemInstanceId(10)],
        }
    }

    // [PRES-143] issue #71 D6 (a): an `ItemRanked` that crosses a rank starts the celebration for that
    // hero's item at the rank reached, its slot popping bigger than a hotbar button.
    #[test]
    fn rank_up_event_starts_the_celebration() {
        let mut celebration = Celebration::default();
        celebration.on_event(&ranked(0, 2));
        let running = celebration.running().copied().expect("running");
        assert_eq!(
            (running.hero, running.item, running.rank),
            (HeroId(1), ItemInstanceId(9), 2)
        );
        let peak = rank_up_pop(theme::RANK_UP_POP_SECS * theme::RANK_UP_POP_RISE).expect("popping");
        assert!(peak.scale > theme::HOTBAR_POP_SCALE, "{peak:?}");
        assert!(ring_at(0.1).is_some_and(|(size, alpha)| size > 1.0 && alpha > 0.0));
        assert!(
            words_at(theme::RANK_UP_SECS / 2.0)
                .is_some_and(|(rise, alpha)| rise > 0.0 && (alpha - 1.0).abs() < f32::EPSILON)
        );
    }

    // [PRES-143] It lasts `RANK_UP_SECS` of real time, then nothing is drawn; a second rank-up restarts it.
    #[test]
    fn celebration_ends_after_its_time() {
        let mut celebration = Celebration::default();
        celebration.on_event(&ranked(1, 2));
        celebration.advance(theme::RANK_UP_SECS * 0.9);
        assert!(celebration.running().is_some());
        celebration.on_event(&ranked(2, 3));
        assert_eq!(
            celebration.running().map(|r| (r.rank, r.age)),
            Some((3, 0.0))
        );
        celebration.advance(f32::NAN);
        assert!(celebration.running().is_some(), "a bad dt ages nothing");
        celebration.advance(theme::RANK_UP_SECS);
        assert_eq!(celebration.running(), None);
        assert_eq!(rank_up_pop(theme::RANK_UP_POP_SECS), None);
        assert_eq!(ring_at(theme::RANK_UP_RING_SECS), None);
        assert_eq!(words_at(theme::RANK_UP_SECS), None);
    }

    // [PRES-143] A merge that only fills the bar celebrates nothing.
    #[test]
    fn merge_without_rank_up_does_not_celebrate() {
        let mut celebration = Celebration::default();
        celebration.on_event(&ranked(1, 1));
        assert_eq!(celebration.running(), None);
    }
}
