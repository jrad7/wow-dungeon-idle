//! The fight as of the tick on screen (`[PRES-023]`, spec 10 §3.6).
//!
//! The sim leads the screen, and a frame cannot be folded from events (spec 10's change log, task
//! 4.0.2), so the player keeps the sim's own view of each tick the screen has not reached. What is
//! shown is therefore `snapshot().combat` for that tick, with every unit's pools, bar, cast, auras and
//! `status`, which is its pose. At most `MAX_LEAD` ticks of it wait.
//!
//! Between fights it keeps the party as `snapshot().run.vitals` has it the same way, for the walk's
//! frames (D10 of Phase 5): only the ticks where it changed, as most of a walk changes nothing.

use std::collections::VecDeque;

use bevy::prelude::*;
use idle_sim::snapshot::{CombatView, MemberVitalsView};

/// The views between the screen and the sim, and the one on screen.
#[derive(Resource, Debug, Default)]
pub struct Frames {
    ahead: VecDeque<(u64, Option<CombatView>)>,
    shown: Option<CombatView>,
    last_tick: Option<u64>,
    walk_ahead: VecDeque<(u64, Option<Vec<MemberVitalsView>>)>,
    walk_shown: Option<Vec<MemberVitalsView>>,
}

impl Frames {
    /// The fight as the screen has it, `None` with none going on.
    pub const fn shown(&self) -> Option<&CombatView> {
        self.shown.as_ref()
    }

    /// The party between fights as the screen has it: `None` during a fight or with no run.
    pub fn walk(&self) -> Option<&[MemberVitalsView]> {
        self.walk_shown.as_deref()
    }

    /// How the party stands between fights at `tick`, `None` in a fight. Kept only where it changed;
    /// a second call for a tick replaces the first, as for [`record`](Self::record).
    pub fn record_walk(&mut self, tick: u64, vitals: Option<Vec<MemberVitalsView>>) {
        if let Some(back) = self.walk_ahead.back_mut().filter(|back| back.0 == tick) {
            back.1 = vitals;
            return;
        }
        let last = self
            .walk_ahead
            .back()
            .map_or(&self.walk_shown, |back| &back.1);
        if *last != vitals {
            self.walk_ahead.push_back((tick, vitals));
        }
    }

    /// The view of the tick after `tick`, if the sim is already there: the next value a bar moves to.
    pub fn after(&self, tick: u64) -> Option<&CombatView> {
        self.ahead
            .front()
            .filter(|front| front.0 == tick + 1)
            .and_then(|front| front.1.as_ref())
    }

    /// The last tick recorded.
    pub const fn last_tick(&self) -> Option<u64> {
        self.last_tick
    }

    /// How the sim stands at `tick`. A second call for a tick replaces the first, as a command's
    /// events fall on the tick it came in (`AbandonRun`).
    pub fn record(&mut self, tick: u64, view: Option<CombatView>) {
        self.last_tick = Some(tick);
        if let Some(back) = self.ahead.back_mut().filter(|back| back.0 == tick) {
            back.1 = view;
            return;
        }
        // The walk: a long run of nothing need not be kept.
        let last = self.ahead.back().map_or(&self.shown, |back| &back.1);
        if view.is_some() || last.is_some() {
            self.ahead.push_back((tick, view));
        }
    }

    /// The screen has reached `tick`.
    pub fn advance_to(&mut self, tick: u64) {
        while let Some(front) = self.ahead.front()
            && front.0 <= tick
        {
            if let Some((_, view)) = self.ahead.pop_front() {
                self.shown = view;
            }
        }
        while let Some(front) = self.walk_ahead.front()
            && front.0 <= tick
        {
            if let Some((_, vitals)) = self.walk_ahead.pop_front() {
                self.walk_shown = vitals;
            }
        }
    }

    /// How many ticks' views are waiting.
    pub fn ahead(&self) -> usize {
        self.ahead.len()
    }

    /// Forget the game.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use idle_sim::snapshot::XpView;

    fn view(started: u64) -> Option<CombatView> {
        Some(CombatView {
            pack: None,
            started: idle_sim::Tick(started),
            atb_full: 0,
            units: Vec::new(),
        })
    }

    // [PRES-023] A view waits for its tick, and the walk between fights costs nothing.
    #[test]
    fn the_screen_gets_each_ticks_view_when_it_reaches_that_tick() {
        let mut frames = Frames::default();
        for tick in 1..100 {
            frames.record(tick, None);
        }
        assert_eq!(frames.ahead(), 0, "nothing to keep on a walk");

        frames.record(100, view(100));
        frames.record(101, view(101));
        frames.record(102, None);
        frames.record(103, None);
        assert_eq!(frames.ahead(), 3);

        frames.advance_to(99);
        assert_eq!(frames.shown(), None);
        frames.advance_to(100);
        assert_eq!(frames.shown(), view(100).as_ref());
        frames.advance_to(101);
        assert_eq!(frames.shown(), view(101).as_ref());
        frames.advance_to(200);
        assert_eq!(frames.shown(), None);
        assert_eq!(frames.ahead(), 0);
    }

    // A command at the tick already recorded replaces what it said, on screen too.
    #[test]
    fn a_second_word_on_a_tick_replaces_the_first() {
        let mut frames = Frames::default();
        frames.record(5, view(5));
        frames.record(5, view(4));
        frames.advance_to(5);
        assert_eq!(frames.shown(), view(4).as_ref());
        frames.record(5, None);
        frames.advance_to(5);
        assert_eq!(frames.shown(), None);
    }

    fn vitals(hp: u32) -> Option<Vec<MemberVitalsView>> {
        Some(vec![MemberVitalsView {
            slot: 0,
            name: "Walker".to_owned(),
            level: 15,
            class: "class:priest".to_owned(),
            hp,
            hp_max: 100,
            resource: None,
            resource_now: 0,
            resource_max: 0,
            dead: false,
            xp: XpView { xp: 0, next: 100 },
        }])
    }

    // [PRES-040] The walk's party waits for its tick like a fight's view, and only a change is kept.
    #[test]
    fn the_walks_party_waits_for_its_tick_and_keeps_only_changes() {
        let mut frames = Frames::default();
        for tick in 1..50 {
            frames.record_walk(tick, vitals(100));
        }
        frames.record_walk(50, None);
        frames.record_walk(60, vitals(40));
        frames.record_walk(60, vitals(45));
        assert_eq!(
            frames.walk_ahead.len(),
            3,
            "a change each, the last replaced"
        );
        frames.advance_to(0);
        assert_eq!(frames.walk(), None);
        frames.advance_to(49);
        assert_eq!(frames.walk(), vitals(100).as_deref());
        frames.advance_to(55);
        assert_eq!(frames.walk(), None, "a fight");
        frames.advance_to(60);
        assert_eq!(frames.walk(), vitals(45).as_deref());
    }
}
