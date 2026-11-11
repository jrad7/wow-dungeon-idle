//! When the sim ticks and when each event is shown (spec 10 §3.4, §4). No Bevy, so a test can feed it
//! a made-up stream (spec 10 §8).
//!
//! Everything here is in game time, in microseconds. The clock runs at real time times the speed, so
//! 4× scales sim advancement, tick length and beat padding by one multiplier, and a change of speed
//! applies to what is already queued (`[PRES-022]`). Spec 10's "pre-scaled by 1/speed" comes out the
//! same in real time.
//!
//! **A beat's padding is the least time before the next event may show**, and quiet ticks count towards
//! it, so one hero swinging every 2.5 s is shown on time and only beats that overlap push the timeline
//! back: "during busy combat" (spec 10 §3.4).
//!
//! **Lag** is the presentation time still owed: how long until the last beat queued has played out, or
//! the lead if that is longer. Spec 10 §3.4's catch-up reads "`lead > MAX_LAG_TICKS`", which cannot happen
//! under `MAX_LEAD`, and overlapping beats are what fall behind (its change log, 2026-11-04).

use std::collections::VecDeque;

use idle_sim::state::Speed;
use idle_sim::{Event, EventKind};

/// Game time per tick (`[ARCH-063]`).
pub const TICK_MS: u64 = 100;
/// The most ticks the sim may run ahead of the presented tick (`[PRES-021]`).
pub const MAX_LEAD: u64 = 20;
/// Catch-up starts when more than this much presentation time is owed (spec 10 §3.4).
pub const MAX_LAG_TICKS: u64 = 30;
/// What catch-up squeezes padding towards.
pub const PADDING_FLOOR_MS: u64 = 250;
/// Owed this much, padding has reached its floor and same-tick spreading collapses. Spec 10 gives the
/// order of catch-up's stages, not where they fall, so these are starting values too.
pub const COLLAPSE_SPREAD_LAG_TICKS: u64 = 2 * MAX_LAG_TICKS;
/// Owed this much, animations are cut to their final frame.
pub const CUT_ANIMATIONS_LAG_TICKS: u64 = 3 * MAX_LAG_TICKS;

const TICK_US: u64 = TICK_MS * 1000;

/// Something that takes presentation time to watch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beat {
    Melee,
    InstantSpell,
    CastFinish,
    Death,
    Resurrect,
    Flee,
    /// `CombatEnded`: the last swing's end, and the party's roar, before the walk or the summary.
    FightEnd,
}

impl Beat {
    /// Spec 10 §4's `BEAT_PADDING`, a presentation table and not content. Death's is shorter than a
    /// human's Death clip of about 2 s, which does not matter: the fight goes on around a falling body,
    /// and `FightEnd` lets the last one land (spec 10's change log, 4.3.2).
    pub const fn padding_ms(self) -> u64 {
        match self {
            Self::Melee => 800,
            Self::InstantSpell => 600,
            Self::CastFinish => 500,
            Self::Death => 1200,
            Self::Resurrect => 1000,
            Self::Flee => 800,
            Self::FightEnd => 1500,
        }
    }
}

/// What catch-up does at a given lag (spec 10 §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catchup {
    /// How far padding has gone from its table value to the floor, in bp.
    pub squeeze_bp: u64,
    pub collapse_spread: bool,
    pub cut_animations: bool,
}

impl Catchup {
    /// The stages at `lag_us` of presentation time owed.
    pub fn for_lag(lag_us: u64) -> Self {
        let engage = MAX_LAG_TICKS * TICK_US;
        let full = COLLAPSE_SPREAD_LAG_TICKS * TICK_US;
        Self {
            squeeze_bp: lag_us.saturating_sub(engage).min(full - engage) * 10_000 / (full - engage),
            collapse_spread: lag_us > full,
            cut_animations: lag_us > CUT_ANIMATIONS_LAG_TICKS * TICK_US,
        }
    }

    /// Whether anything is compressed at all.
    pub fn engaged(self) -> bool {
        self.squeeze_bp > 0
    }

    /// `table_us` of padding after the squeeze. A value already under the floor stays as it is.
    fn padding_us(self, table_us: u64) -> u64 {
        let floor = PADDING_FLOOR_MS * 1000;
        table_us - table_us.saturating_sub(floor) * self.squeeze_bp / 10_000
    }
}

/// An event whose moment has come.
#[derive(Clone, Debug, PartialEq)]
pub struct Released {
    pub event: Event,
    /// Lag has reached catch-up's last stage: show this event's animation at its final frame.
    pub cut_animation: bool,
}

#[derive(Debug)]
struct Entry {
    event: Event,
    /// Where it falls inside its tick (seq spreading).
    offset_us: u64,
    /// The least time before the next event, before any squeeze. The last event of a beat carries it,
    /// so the hit is out when the wait starts and the next hero's swing is not.
    padding_us: u64,
}

/// The sim's budget, the presented tick, and the timeline between them.
#[derive(Debug, Default)]
pub struct Pacer {
    /// `Some` is a script's fixed ticks a frame, in place of the clock.
    ticks_per_frame: Option<u32>,
    queue: VecDeque<Entry>,
    sim_budget_us: u64,
    play_us: u64,
    sim_tick: u64,
    presented_tick: u64,
    into_tick_us: u64,
    /// How long until the next event may show.
    hold_us: u64,
    /// How long until the last beat queued has played out.
    tail_us: u64,
    /// The tick of the last event let out.
    last_released_tick: u64,
}

pub const fn factor(speed: Speed) -> u64 {
    match speed {
        Speed::X1 => 1,
        Speed::X2 => 2,
        Speed::X4 => 4,
    }
}

/// An ability's visible result, a level of threat or a pool moving: it plays inside the beat.
const fn within_a_beat(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Damage { .. }
            | EventKind::Heal { .. }
            | EventKind::HpRegen { .. }
            | EventKind::ResourceChanged { .. }
            | EventKind::ThreatChanged { .. }
            | EventKind::AuraApplied { .. }
            | EventKind::AuraRefreshed { .. }
            | EventKind::AuraRemoved { .. }
            | EventKind::AuraExpired { .. }
            | EventKind::CastInterrupted { .. }
    )
}

impl Pacer {
    /// Real time, or a fixed number of ticks each frame.
    pub fn new(ticks_per_frame: Option<u32>) -> Self {
        Self {
            ticks_per_frame,
            ..Self::default()
        }
    }

    /// A script's fixed pace: no clock, so nothing to wait for.
    pub const fn is_fixed(&self) -> bool {
        self.ticks_per_frame.is_some()
    }

    /// A new pace from the next frame, keeping the game: a test fast-forwards the runs before the one it
    /// watches in real time (`tests/app/models_freed.rs`).
    pub const fn set_ticks_per_frame(&mut self, ticks_per_frame: Option<u32>) {
        self.ticks_per_frame = ticks_per_frame;
    }

    /// The game time a frame stands for at a script's fixed pace, in µs; `None` on the clock. A
    /// presentation timer (the summary's countdown) runs on this, so a fast-forwarded script waits no
    /// real time for it.
    pub fn fixed_frame_us(&self) -> Option<u64> {
        self.ticks_per_frame.map(|ticks| u64::from(ticks) * TICK_US)
    }

    /// Forget the game, keeping how it was started.
    pub fn clear(&mut self) {
        *self = Self::new(self.ticks_per_frame);
    }

    /// A game that starts at `tick`, as a loaded save does: the screen is there already, so its frames
    /// are the save's own from the first frame (`crate::screens`' load goes through this).
    pub fn resume_at(&mut self, tick: u64) {
        self.clear();
        self.sim_tick = tick;
        self.presented_tick = tick;
        self.last_released_tick = tick;
    }

    /// The tick on screen.
    pub const fn presented_tick(&self) -> u64 {
        self.presented_tick
    }

    /// The tick whose state the frames show (`[PRES-023]`). The clock can reach a tick while a beat
    /// before it still holds, and a bar must not move before its hit shows, so a tick counts from the
    /// moment its first event is out, or from the clock if it has none.
    pub fn frame_tick(&self) -> u64 {
        self.queue.front().map_or(self.presented_tick, |front| {
            let before = front.event.tick.0.saturating_sub(1);
            self.presented_tick.min(before.max(self.last_released_tick))
        })
    }

    /// How far the clock is into the tick after the presented one, from 0 to 1.
    pub fn into_tick(&self) -> f32 {
        self.into_tick_us as f32 / TICK_US as f32
    }

    /// The tick of the next event waiting.
    pub fn next_tick(&self) -> Option<u64> {
        self.queue.front().map(|front| front.event.tick.0)
    }

    /// How far the sim is ahead of the screen.
    pub const fn lead(&self) -> u64 {
        self.sim_tick.saturating_sub(self.presented_tick)
    }

    /// Events waiting.
    pub fn depth(&self) -> usize {
        self.queue.len()
    }

    /// Presentation time owed, in microseconds (this module's doc).
    pub const fn lag_us(&self) -> u64 {
        let lead_us = (self.lead() * TICK_US).saturating_sub(self.into_tick_us);
        if self.tail_us > lead_us {
            self.tail_us
        } else {
            lead_us
        }
    }

    /// The events waiting, oldest first.
    pub fn waiting(&self) -> impl Iterator<Item = &Event> {
        self.queue.iter().map(|entry| &entry.event)
    }

    /// Catch-up as of now. Cut-ins read this, as they are off when lagging (task 4.3.4).
    pub fn catchup(&self) -> Catchup {
        Catchup::for_lag(self.lag_us())
    }

    /// The sim's clock now reads `tick`.
    pub const fn note_sim_tick(&mut self, tick: u64) {
        self.sim_tick = tick;
    }

    /// New events, in order. `ability` says which beat an `AbilityUsed` is, as content knows.
    pub fn push(&mut self, events: Vec<Event>, ability: impl Fn(&str) -> Beat) {
        let first = self.queue.len();
        for event in events {
            self.sim_tick = self.sim_tick.max(event.tick.0);
            self.queue.push_back(Entry {
                event,
                offset_us: 0,
                padding_us: 0,
            });
        }
        let mut from = first;
        while from < self.queue.len() {
            let tick = self.queue[from].event.tick;
            let mut to = from;
            while to < self.queue.len() && self.queue[to].event.tick == tick {
                to += 1;
            }
            self.schedule_tick(from, to, &ability);
            for at in from..to {
                self.extend_tail(at);
            }
            from = to;
        }
    }

    /// Spreads one tick's events and sets its beats (spec 10 §3.4). A push holds whole ticks, or the
    /// commands' events at the current one, so position stands for `seq` however it started.
    fn schedule_tick(&mut self, from: usize, to: usize, ability: &impl Fn(&str) -> Beat) {
        let count = (to - from) as u64;
        let mut open: Option<Beat> = None;
        for at in from..to {
            self.queue[at].offset_us = (at - from) as u64 * TICK_US / count;
            let starts = match &self.queue[at].event.kind {
                EventKind::AbilityUsed { ability: id, .. } => Some(ability(id)),
                EventKind::UnitDied { .. } => Some(Beat::Death),
                EventKind::UnitResurrected { .. } => Some(Beat::Resurrect),
                EventKind::UnitFled { .. } => Some(Beat::Flee),
                EventKind::CombatEnded { .. } => Some(Beat::FightEnd),
                _ => None,
            };
            let closes = starts.is_some() || !within_a_beat(&self.queue[at].event.kind);
            if closes && let Some(beat) = open.take() {
                self.pad(at - 1, beat);
            }
            open = starts.or(open);
        }
        if let Some(beat) = open {
            self.pad(to - 1, beat);
        }
    }

    fn pad(&mut self, at: usize, beat: Beat) {
        self.queue[at].padding_us = beat.padding_ms() * 1000;
    }

    /// The queued event at `at` shows when its tick comes round or the beat before it has played out,
    /// whichever is later, and then holds its own padding.
    fn extend_tail(&mut self, at: usize) {
        let entry = &self.queue[at];
        let ticks_away = entry.event.tick.0.saturating_sub(self.presented_tick);
        let natural = (ticks_away * TICK_US + entry.offset_us).saturating_sub(self.into_tick_us);
        self.tail_us = self.tail_us.max(natural) + entry.padding_us;
    }

    /// Real time passed: the sim earns its share. What it cannot spend under `MAX_LEAD` is gone, not
    /// owed, so a long frame cannot run away (`[PRES-021]`, the cold browser's freeze).
    pub fn earn(&mut self, dt_us: u64, speed: Speed) {
        self.sim_budget_us = match self.ticks_per_frame {
            Some(ticks) => u64::from(ticks) * TICK_US,
            None => self.sim_budget_us + dt_us * factor(speed),
        };
        let room = MAX_LEAD.saturating_sub(self.lead());
        if self.sim_budget_us >= (room + 1) * TICK_US {
            self.sim_budget_us = room * TICK_US;
        }
    }

    /// Whether the sim may tick now, paying for it if so. The caller ticks and says so through
    /// [`note_sim_tick`](Self::note_sim_tick).
    pub const fn spend_tick(&mut self) -> bool {
        if self.sim_budget_us < TICK_US || self.lead() >= MAX_LEAD {
            return false;
        }
        self.sim_budget_us -= TICK_US;
        true
    }

    /// Real time passed: the timeline earns its share. Pull with [`pop_due`](Self::pop_due).
    pub const fn play(&mut self, dt_us: u64, speed: Speed) {
        self.play_us += dt_us * factor(speed);
    }

    /// The next event whose moment has come, or `None` with the time played out. Time cannot be
    /// banked once the screen has reached the sim.
    pub fn pop_due(&mut self) -> Option<Released> {
        loop {
            let catchup = self.catchup();
            let due = self
                .queue
                .front()
                .filter(|front| front.event.tick.0 <= self.presented_tick)
                .map(|front| {
                    let late = front.event.tick.0 < self.presented_tick;
                    if late || catchup.collapse_spread {
                        0
                    } else {
                        front.offset_us
                    }
                });
            if let Some(at) = due {
                if at > self.into_tick_us {
                    if !self.walk_to(at) {
                        return None;
                    }
                    continue;
                }
                self.spend(self.hold_us.min(self.play_us));
                if self.hold_us > 0 {
                    return None;
                }
                return self.release(catchup);
            }
            if !self.walk_to(TICK_US) {
                return None;
            }
            if self.presented_tick >= self.sim_tick {
                self.spend(self.play_us);
                return None;
            }
            self.presented_tick += 1;
            self.into_tick_us = 0;
        }
    }

    /// Spends play time to reach `at` in this tick, and says whether it got there.
    fn walk_to(&mut self, at: u64) -> bool {
        let spent = at.saturating_sub(self.into_tick_us).min(self.play_us);
        self.into_tick_us += spent;
        self.spend(spent);
        self.into_tick_us >= at
    }

    /// Time passes, for the beat on screen and all that is owed. `us` is at most `play_us`.
    const fn spend(&mut self, us: u64) {
        self.play_us -= us;
        self.hold_us = self.hold_us.saturating_sub(us);
        self.tail_us = self.tail_us.saturating_sub(us);
    }

    fn release(&mut self, catchup: Catchup) -> Option<Released> {
        let entry = self.queue.pop_front()?;
        self.last_released_tick = entry.event.tick.0;
        let padding_us = catchup.padding_us(entry.padding_us);
        self.hold_us = padding_us;
        self.tail_us = self.tail_us.saturating_sub(entry.padding_us - padding_us);
        Some(Released {
            event: entry.event,
            cut_animation: catchup.cut_animations,
        })
    }

    /// The next event at once, for where nothing is watched: the hub, and a script's fixed pace. With
    /// the queue empty the screen is at the sim.
    pub fn pop_now(&mut self) -> Option<Released> {
        self.hold_us = 0;
        self.tail_us = 0;
        let Some(entry) = self.queue.pop_front() else {
            self.presented_tick = self.sim_tick;
            self.into_tick_us = 0;
            self.play_us = 0;
            return None;
        };
        self.presented_tick = self.presented_tick.max(entry.event.tick.0);
        self.last_released_tick = entry.event.tick.0;
        self.into_tick_us = 0;
        Some(Released {
            event: entry.event,
            cut_animation: false,
        })
    }

    /// In `Run::Choice` the player is suspended (`[PRES-002]`) and only an answer moves it: the next
    /// event if the queue holds one, up to and including the answer (spec 10 §3.4).
    pub fn pop_to_answer(&mut self) -> Option<Released> {
        let answered = self.queue.iter().any(|entry| {
            matches!(
                entry.event.kind,
                EventKind::ChoiceResolved { .. } | EventKind::ChoiceWithdrawn { .. }
            )
        });
        if answered { self.pop_now() } else { None }
    }
}

#[cfg(test)]
mod tests {
    use idle_sim::Tick;
    use idle_sim::state::{ChoiceId, UnitId};

    use super::*;

    const FRAME_US: u64 = 16_667;

    fn at(tick: u64, seq: u32, kind: EventKind) -> Event {
        Event {
            tick: Tick(tick),
            seq,
            kind,
        }
    }

    fn swing(unit: u32) -> EventKind {
        EventKind::AbilityUsed {
            unit: UnitId(unit),
            ability: "ability:strike".to_owned(),
            targets: Vec::new(),
        }
    }

    fn atb(unit: u32) -> EventKind {
        EventKind::AtbFilled { unit: UnitId(unit) }
    }

    fn threat() -> EventKind {
        EventKind::ThreatChanged {
            unit: UnitId(1),
            target: UnitId(2),
            now: 1,
        }
    }

    fn melee(_: &str) -> Beat {
        Beat::Melee
    }

    // [PRES-023] While a beat holds, the frames wait at the tick before the next hit, though the clock
    // has reached it, and they move with its first event.
    #[test]
    fn the_frames_wait_for_the_hit_that_changes_them() {
        let mut pacer = Pacer::new(None);
        pacer.push(
            vec![at(1, 0, swing(1)), at(3, 0, swing(2)), at(3, 1, threat())],
            melee,
        );
        pacer.note_sim_tick(3);
        pacer.play(100 * 1000, Speed::X1);
        pacer.play(100 * 1000, Speed::X1);
        assert!(pacer.pop_due().is_some(), "the first swing");
        assert_eq!(pacer.frame_tick(), 1);
        pacer.play(300 * 1000, Speed::X1);
        assert!(
            pacer.pop_due().is_none(),
            "held by the first swing's padding"
        );
        assert_eq!(pacer.presented_tick(), 3, "the clock is there");
        assert_eq!(pacer.frame_tick(), 2, "the frames are not");
        pacer.play(800 * 1000, Speed::X1);
        assert!(pacer.pop_due().is_some(), "the second swing");
        assert_eq!(pacer.frame_tick(), 3, "out with its first event");
    }

    /// What a run looks like to the pacer: `stream(tick)` is what the sim emits on a tick.
    struct Rig<F> {
        pacer: Pacer,
        stream: F,
        now: u64,
        speed: Speed,
        real_us: u64,
        peak_lead: u64,
        /// When each event came out, in real time, and how far the sim was then.
        out: Vec<(u64, Event)>,
    }

    impl<F: FnMut(u64) -> Vec<Event>> Rig<F> {
        fn new(stream: F) -> Self {
            Self {
                pacer: Pacer::new(None),
                stream,
                now: 0,
                speed: Speed::X1,
                real_us: 0,
                peak_lead: 0,
                out: Vec::new(),
            }
        }

        /// One frame, in the player's order.
        fn frame(&mut self, dt_us: u64) {
            self.real_us += dt_us;
            self.pacer.earn(dt_us, self.speed);
            while self.pacer.spend_tick() {
                self.now += 1;
                self.pacer.note_sim_tick(self.now);
                let events = (self.stream)(self.now);
                self.pacer.push(events, melee);
                self.peak_lead = self.peak_lead.max(self.pacer.lead());
                assert!(self.pacer.lead() <= MAX_LEAD, "lead {}", self.pacer.lead());
            }
            self.pacer.play(dt_us, self.speed);
            while let Some(released) = self.pacer.pop_due() {
                self.out.push((self.real_us, released.event));
            }
            assert!(self.pacer.lead() <= MAX_LEAD, "lead {}", self.pacer.lead());
        }

        fn run(&mut self, frames: u32) {
            for _ in 0..frames {
                self.frame(FRAME_US);
            }
        }

        /// When the event of this tick and seq came out.
        fn when(&self, tick: u64, seq: u32) -> u64 {
            self.out
                .iter()
                .find(|(_, event)| event.tick.0 == tick && event.seq == seq)
                .map(|(when, _)| *when)
                .unwrap_or_else(|| panic!("{tick}/{seq} never came out"))
        }
    }

    /// Eleven units swinging every 25 ticks: spec 10's busy fight.
    fn busy_fight(tick: u64) -> Vec<Event> {
        let mut events = Vec::new();
        for unit in 0..11u32 {
            if (tick + u64::from(unit) * 2).is_multiple_of(25) {
                let seq = events.len() as u32;
                events.push(at(tick, seq, swing(unit)));
            }
        }
        events
    }

    // [PRES-021] Under the heaviest stream the lead stays within MAX_LEAD (the rig asserts it each
    // tick), it does reach it, and the sim goes on as the timeline drains.
    #[test]
    fn lead_never_exceeds_max_lead_and_ticking_resumes() {
        let mut rig = Rig::new(|tick| vec![at(tick, 0, swing(0))]);
        rig.run(600);
        assert_eq!(rig.peak_lead, MAX_LEAD, "a swing each tick reaches it");
        let at_peg = rig.now;
        rig.run(600);
        assert!(rig.now > at_peg, "ticking resumes as beats are shown");
        // Compressed to the floor, as long as it stays pegged: a tick per 250 ms.
        assert!(rig.now >= at_peg + 30, "{} -> {}", at_peg, rig.now);
    }

    // [PRES-021] One 12 s frame (the cold browser's freeze) costs at most MAX_LEAD ticks and leaves
    // nothing owed. Also at 4×, where it would earn 480.
    #[test]
    fn one_long_frame_costs_at_most_max_lead_ticks() {
        for speed in [Speed::X1, Speed::X4] {
            let mut pacer = Pacer::new(None);
            pacer.earn(12_000_000, speed);
            let mut ticks = 0;
            while pacer.spend_tick() {
                ticks += 1;
                pacer.note_sim_tick(ticks);
            }
            assert_eq!(ticks, MAX_LEAD, "{speed:?}");

            // The frame after it, with the screen caught up, earns only what it lasted.
            pacer.play(12_000_000, speed);
            assert_eq!(pacer.pop_due(), None);
            assert_eq!(pacer.lead(), 0);
            pacer.earn(FRAME_US, speed);
            let mut more = 0;
            while pacer.spend_tick() {
                more += 1;
            }
            assert_eq!(more, 0, "{speed:?}: the excess is gone");
        }
    }

    // [PRES-021] The remainder of a tick carries from frame to frame.
    #[test]
    fn the_budget_carries_its_remainder() {
        let mut pacer = Pacer::new(None);
        pacer.earn(150_000, Speed::X1);
        assert!(pacer.spend_tick());
        pacer.note_sim_tick(1);
        assert!(!pacer.spend_tick());
        pacer.earn(50_000, Speed::X1);
        assert!(pacer.spend_tick());
    }

    // [PRES-025] Same-tick events come out in seq order, across its 100 ms and distinctly, and the
    // walk's quiet ticks cost 100 ms each.
    #[test]
    fn same_tick_events_keep_order_and_spread_over_the_tick() {
        let mut rig = Rig::new(|tick| {
            if tick == 3 {
                vec![
                    at(3, 0, atb(0)),
                    at(3, 1, atb(1)),
                    at(3, 2, atb(2)),
                    at(3, 3, atb(3)),
                ]
            } else {
                Vec::new()
            }
        });
        rig.run(120);
        let order: Vec<u32> = rig.out.iter().map(|(_, event)| event.seq).collect();
        assert_eq!(order, [0, 1, 2, 3]);
        let (first, last) = (rig.when(3, 0), rig.when(3, 3));
        // 75 ms from first to last, to within a frame.
        assert!(last - first >= 75_000 - FRAME_US, "{}", last - first);
        assert!(last - first <= 75_000 + FRAME_US, "{}", last - first);
        assert!(rig.pacer.lead() <= 1, "quiet ticks leave no lead");
    }

    // Spec 10 §3.4's beat: the hit and its threat come with the swing, and the next hero's swing in
    // the same tick waits out the padding.
    #[test]
    fn a_beat_holds_after_its_hit_and_before_the_next_swing() {
        let mut rig = Rig::new(|tick| {
            if tick == 2 {
                vec![
                    at(2, 0, swing(0)),
                    at(2, 1, threat()),
                    at(2, 2, swing(1)),
                    at(2, 3, threat()),
                ]
            } else {
                Vec::new()
            }
        });
        rig.run(240);
        let (hit, next) = (rig.when(2, 1), rig.when(2, 2));
        assert!(rig.when(2, 0) + 60_000 >= hit, "the hit is not held back");
        let gap = next - hit;
        assert!(gap >= 800_000 - FRAME_US, "{gap}");
        assert!(gap <= 800_000 + 25_000 + 2 * FRAME_US, "{gap}");
    }

    // A killing blow: the hold is before the fight's end, so the body falls in the fight, and the fight's
    // end holds in its turn. Any event that is not part of the beat closes it.
    #[test]
    fn a_beat_ends_before_what_is_not_part_of_it() {
        let mut pacer = Pacer::new(None);
        pacer.note_sim_tick(1);
        pacer.push(
            vec![
                at(1, 0, swing(0)),
                at(1, 1, threat()),
                at(
                    1,
                    2,
                    EventKind::UnitDied {
                        unit: UnitId(9),
                        killer: None,
                    },
                ),
                at(
                    1,
                    3,
                    EventKind::CombatEnded {
                        victory: true,
                        totals: Vec::new(),
                    },
                ),
            ],
            melee,
        );
        let padding: Vec<u64> = pacer.queue.iter().map(|e| e.padding_us).collect();
        assert_eq!(padding, [0, 800_000, 1_200_000, 1_500_000]);
        // The swing's tick is 100 ms away; its hit at 25 ms, then the beats' padding end to end.
        assert_eq!(pacer.lag_us(), 125_000 + 3_500_000);
    }

    // Spec 10 §3.4: padding overlaps quiet time. One swing with room around it is on time, so a lone
    // hero costs the sim nothing and the lead stays where it was.
    #[test]
    fn padding_overlaps_quiet_ticks() {
        let mut rig = Rig::new(|tick| {
            if tick.is_multiple_of(25) {
                vec![at(tick, 0, swing(0))]
            } else {
                Vec::new()
            }
        });
        rig.run(1800); // 30 s.
        assert!(rig.now >= 298, "{}", rig.now);
        assert!(rig.pacer.lead() <= 2, "lead {}", rig.pacer.lead());
        assert!(!rig.pacer.catchup().engaged());
        let gap = rig.when(50, 0) - rig.when(25, 0);
        assert!(gap.abs_diff(2_500_000) <= 2 * FRAME_US, "{gap}");
    }

    // Spec 10 §4: each kind of beat holds its own time.
    #[test]
    fn beats_take_the_tables_padding() {
        let cases = [
            (Beat::Melee, 800),
            (Beat::InstantSpell, 600),
            (Beat::CastFinish, 500),
        ];
        for (beat, ms) in cases {
            let mut pacer = Pacer::new(None);
            pacer.note_sim_tick(1);
            pacer.push(vec![at(1, 0, swing(0))], |_| beat);
            assert_eq!(pacer.queue[0].padding_us, ms * 1000);
        }
        let kinds = [
            (
                EventKind::UnitResurrected {
                    unit: UnitId(0),
                    hp: 1,
                },
                1000,
            ),
            (EventKind::UnitFled { unit: UnitId(0) }, 800),
        ];
        for (kind, ms) in kinds {
            let mut pacer = Pacer::new(None);
            pacer.note_sim_tick(1);
            pacer.push(vec![at(1, 0, kind)], melee);
            assert_eq!(pacer.queue[0].padding_us, ms * 1000);
        }
    }

    // Spec 10 §3.4's stages, in its order, engaging only above MAX_LAG_TICKS.
    #[test]
    fn catchup_engages_above_max_lag_and_goes_in_stages() {
        let ticks = |n: u64| n * TICK_US;
        assert!(!Catchup::for_lag(ticks(MAX_LAG_TICKS)).engaged(), "at it");
        let just_over = Catchup::for_lag(ticks(MAX_LAG_TICKS) + 1000);
        assert!(just_over.engaged());
        assert!(!just_over.collapse_spread);

        let half = Catchup::for_lag(ticks(45));
        assert_eq!(half.squeeze_bp, 5000);
        assert_eq!(half.padding_us(800_000), 525_000);
        assert!(!half.collapse_spread);

        let floor = Catchup::for_lag(ticks(COLLAPSE_SPREAD_LAG_TICKS));
        assert_eq!(floor.padding_us(800_000), PADDING_FLOOR_MS * 1000);
        assert_eq!(floor.padding_us(1_200_000), PADDING_FLOOR_MS * 1000);
        assert_eq!(floor.padding_us(100_000), 100_000, "under the floor stays");
        assert_eq!(floor.padding_us(0), 0);
        assert!(!floor.collapse_spread, "padding gets there first");

        let collapsed = Catchup::for_lag(ticks(COLLAPSE_SPREAD_LAG_TICKS) + 1000);
        assert!(collapsed.collapse_spread);
        assert!(!collapsed.cut_animations);

        let cut = Catchup::for_lag(ticks(CUT_ANIMATIONS_LAG_TICKS) + 1000);
        assert!(cut.collapse_spread && cut.cut_animations);
    }

    // Catch-up on a stream: an empty lag plays beats at full length, a long queue squeezes them,
    // collapses spreading, and marks animations cut, and all of it lets go as the queue drains.
    #[test]
    fn a_long_queue_compresses_and_recovers() {
        let mut pacer = Pacer::new(None);
        pacer.note_sim_tick(1);
        pacer.push((0..20).map(|seq| at(1, seq, swing(seq))).collect(), melee);
        assert!(pacer.catchup().cut_animations, "20 beats owe 16 s");

        pacer.play(100_000, Speed::X1);
        let first = pacer.pop_due().expect("offset 0 is due");
        assert!(first.cut_animation);
        assert_eq!(pacer.hold_us, PADDING_FLOOR_MS * 1000);

        let mut last = None;
        for _ in 0..1000 {
            pacer.play(FRAME_US, Speed::X1);
            while let Some(released) = pacer.pop_due() {
                last = Some(released);
            }
        }
        assert_eq!(pacer.depth(), 0);
        let last = last.expect("the rest came out");
        assert!(!last.cut_animation, "the last beats owe little");
        assert_eq!(pacer.lag_us(), 0);
    }

    // [PRES-022] 4× does in a quarter of the real time what 1× does, sim and beats alike, and shows
    // the same events in the same order.
    #[test]
    fn four_times_speed_scales_the_sim_and_the_beats_together() {
        let stream = |tick: u64| {
            if tick.is_multiple_of(40) {
                vec![at(tick, 0, swing(0)), at(tick, 1, threat())]
            } else {
                Vec::new()
            }
        };
        let mut slow = Rig::new(stream);
        let mut fast = Rig::new(stream);
        fast.speed = Speed::X4;
        slow.run(2400);
        fast.run(600);
        assert!(
            slow.now.abs_diff(fast.now) <= 1,
            "{} {}",
            slow.now,
            fast.now
        );

        let seen = |rig: &Rig<_>| -> Vec<(u64, u32)> {
            rig.out
                .iter()
                .map(|(_, event)| (event.tick.0, event.seq))
                .collect()
        };
        let (slow_seen, fast_seen) = (seen(&slow), seen(&fast));
        let shared = slow_seen.len().min(fast_seen.len());
        assert!(shared >= 4, "{shared}");
        assert_eq!(slow_seen[..shared], fast_seen[..shared]);

        // A beat's real length is a quarter, to within a frame at each end.
        let gap = |rig: &Rig<_>| rig.when(80, 0) - rig.when(40, 1);
        let (slow_gap, fast_gap) = (gap(&slow), gap(&fast));
        assert!(
            (fast_gap * 4).abs_diff(slow_gap) <= 8 * FRAME_US,
            "{slow_gap} {fast_gap}"
        );
    }

    // [PRES-022] A change of speed reaches what is already queued.
    #[test]
    fn a_change_of_speed_applies_to_the_queue() {
        let mut pacer = Pacer::new(None);
        pacer.note_sim_tick(1);
        pacer.push(vec![at(1, 0, swing(0)), at(1, 1, swing(1))], melee);
        pacer.play(100_000, Speed::X1);
        assert!(pacer.pop_due().is_some());
        // 800 ms of game time to the next swing: 199 ms at 4× is not quite that.
        pacer.play(199_000, Speed::X4);
        assert!(pacer.pop_due().is_none());
        pacer.play(1000, Speed::X4);
        assert!(pacer.pop_due().is_some());
    }

    // A script's pace: the number it asked for, under the same cap, from no clock.
    #[test]
    fn a_fixed_pace_ignores_the_clock_but_not_the_cap() {
        let mut pacer = Pacer::new(Some(7));
        pacer.earn(0, Speed::X1);
        let mut ticks = 0;
        while pacer.spend_tick() {
            ticks += 1;
        }
        assert_eq!(ticks, 7);

        let mut pacer = Pacer::new(Some(50));
        pacer.earn(0, Speed::X1);
        let mut ticks = 0;
        while pacer.spend_tick() {
            ticks += 1;
            pacer.note_sim_tick(ticks);
        }
        assert_eq!(ticks, MAX_LEAD);
    }

    // Where nothing is watched, events come at once and the screen is at the sim.
    #[test]
    fn pop_now_ignores_the_clock_and_reaches_the_sim() {
        let mut pacer = Pacer::new(None);
        pacer.note_sim_tick(40);
        pacer.push(vec![at(40, 0, swing(0)), at(40, 1, swing(1))], melee);
        assert!(pacer.pop_now().is_some());
        assert_eq!(pacer.presented_tick(), 40);
        assert!(pacer.pop_now().is_some());
        assert_eq!(pacer.pop_now(), None);
        assert_eq!((pacer.lead(), pacer.lag_us()), (0, 0));
    }

    // [PRES-002] A choice suspends the timeline, and only its answer moves it, through the answer.
    #[test]
    fn a_suspended_timeline_moves_only_for_an_answer() {
        let mut pacer = Pacer::new(None);
        pacer.note_sim_tick(5);
        pacer.push(vec![at(5, 0, atb(0))], melee);
        assert_eq!(pacer.pop_to_answer(), None);
        assert_eq!(pacer.depth(), 1);

        pacer.push(
            vec![
                at(
                    5,
                    1,
                    EventKind::ChoiceWithdrawn {
                        choice: ChoiceId(1),
                    },
                ),
                at(5, 2, atb(1)),
            ],
            melee,
        );
        assert_eq!(pacer.pop_to_answer().map(|r| r.event.seq), Some(0));
        assert_eq!(pacer.pop_to_answer().map(|r| r.event.seq), Some(1));
        assert_eq!(pacer.pop_to_answer(), None, "the rest waits for the clock");
        assert_eq!(pacer.depth(), 1);
    }

    // A command's event at a tick already passed is due at once, and keeps its place in the queue.
    #[test]
    fn an_event_behind_the_screen_is_due_at_once() {
        let mut pacer = Pacer::new(None);
        pacer.note_sim_tick(10);
        pacer.play(2_000_000, Speed::X1);
        assert_eq!(pacer.pop_due(), None);
        assert_eq!(pacer.presented_tick(), 10);
        pacer.push(vec![at(10, 0, atb(0)), at(10, 1, atb(1))], melee);
        pacer.play(1000, Speed::X1);
        // The tick's own 100 ms is spent, so both are behind the clock and come together.
        assert!(pacer.pop_due().is_some());
        assert!(pacer.pop_due().is_some());
    }

    // [PRES-100] The timeline does not grow in steady state: a busy fight's queue keeps its storage.
    #[test]
    fn the_timeline_keeps_its_storage_in_steady_state() {
        let mut rig = Rig::new(busy_fight);
        rig.run(1200);
        let capacity = rig.pacer.queue.capacity();
        rig.run(12_000);
        assert_eq!(rig.pacer.queue.capacity(), capacity);
        assert!(rig.out.len() > 300, "{}", rig.out.len());
    }

    // The busy fight of spec 10 §3.4 settles, and no event is ever dropped. `MAX_LEAD` holds the sim
    // before lag reaches the floor, so padding settles between its table value and the floor, and the
    // worst case takes about half as long again to watch.
    #[test]
    fn a_busy_fight_keeps_up_and_drops_nothing() {
        let mut rig = Rig::new(busy_fight);
        rig.run(3600); // A minute.
        assert!(rig.now >= 380, "the sim got {} of 600 ticks", rig.now);
        let order: Vec<(u64, u32)> = rig
            .out
            .iter()
            .map(|(_, event)| (event.tick.0, event.seq))
            .collect();
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(order, sorted);
        let emitted: usize = (1..=rig.now).map(|tick| busy_fight(tick).len()).sum();
        assert_eq!(order.len() + rig.pacer.depth(), emitted);
    }
}
