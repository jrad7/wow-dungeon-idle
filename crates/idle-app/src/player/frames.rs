//! The fight as of the tick on screen (`[PRES-023]`, spec 10 §3.6).
//!
//! The sim leads the screen, and a frame cannot be folded from events (spec 10's change log, task
//! 4.0.2), so the player keeps the sim's own view of each tick the screen has not reached. What is
//! shown is therefore `snapshot().combat` for that tick, with every unit's pools, bar, cast, auras and
//! `status`, which is its pose. At most `MAX_LEAD` ticks of it wait.

use std::collections::VecDeque;

use bevy::prelude::*;
use idle_sim::snapshot::CombatView;

/// The views between the screen and the sim, and the one on screen.
#[derive(Resource, Debug, Default)]
pub struct Frames {
    ahead: VecDeque<(u64, Option<CombatView>)>,
    shown: Option<CombatView>,
    last_tick: Option<u64>,
}

impl Frames {
    /// The fight as the screen has it, `None` with none going on.
    pub const fn shown(&self) -> Option<&CombatView> {
        self.shown.as_ref()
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
}
