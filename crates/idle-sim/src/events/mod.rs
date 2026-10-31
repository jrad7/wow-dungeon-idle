//! The event log, the contract with presentation: spec 03 §7, ADR-0007.
//! Tags: SIM-050, SIM-051, SIM-052, SIM-053.
//!
//! `EventKind` grows with the systems that emit it; spec 03 §7 lists the
//! v1 set. Adding a variant is additive (`[SIM-052]`); changing or removing
//! one updates spec 10 and the goldens in the same change.

use serde::{Deserialize, Serialize};

use idle_content::common::School;

use crate::state::{Choice, ChoiceId, Tick, UnitId};

/// One thing that happened, stamped with its tick and its order within the
/// tick (`seq`, spec 03 §14 Q1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Event {
    pub tick: Tick,
    pub seq: u32,
    pub kind: EventKind,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum EventKind {
    /// A system needs input; the game pauses (spec 03 §6).
    ChoiceRequested {
        choice: Choice,
    },
    ChoiceResolved {
        choice: ChoiceId,
        option: u8,
        by: ResolvedBy,
    },
    // combat: what effects did (spec 05 `[ABIL-014]`, task 1.3.2)
    /// `amount` is the damage that reached HP after absorbs, overkill
    /// included; `overkill` is the part beyond 0 HP (`[COMBAT-033]`).
    Damage {
        source: UnitId,
        target: UnitId,
        amount: u32,
        school: School,
        crit: bool,
        absorbed: u32,
        overkill: u32,
        /// Target HP after the hit.
        hp: u32,
    },
    /// `amount` includes `overheal`.
    Heal {
        source: UnitId,
        target: UnitId,
        amount: u32,
        school: School,
        crit: bool,
        overheal: u32,
        /// Target HP after the heal.
        hp: u32,
    },
    /// Aura ids are content id strings (`[DOM-031]`).
    AuraApplied {
        target: UnitId,
        aura: String,
        source: Option<UnitId>,
        stacks: u8,
        until: Option<Tick>,
    },
    AuraRefreshed {
        target: UnitId,
        aura: String,
        source: Option<UnitId>,
        stacks: u8,
        until: Option<Tick>,
    },
    AuraRemoved {
        target: UnitId,
        aura: String,
    },
    ResourceChanged {
        unit: UnitId,
        delta: i32,
        now: u32,
    },
    CastInterrupted {
        unit: UnitId,
    },
    UnitFled {
        unit: UnitId,
    },
    UnitResurrected {
        unit: UnitId,
        hp: u32,
    },
    /// An inactive unit (reinforcement) joins the fight (`Effect::Activate`).
    UnitActivated {
        unit: UnitId,
    },
}

/// Who resolved a choice (spec 03 §6).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResolvedBy {
    Player,
    Policy,
}

/// Collects events between drains and stamps `tick` and `seq`. `seq`
/// restarts at 0 on every new tick and keeps counting across a drain, so
/// events emitted by `apply` between two ticks follow the tick's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventBuffer {
    events: Vec<Event>,
    tick: Tick,
    next_seq: u32,
}

impl EventBuffer {
    /// Appends an event at `tick` (spec DEVELOPMENT §3.1: every event goes
    /// through here).
    pub fn emit(&mut self, tick: Tick, kind: EventKind) {
        if tick != self.tick {
            self.tick = tick;
            self.next_seq = 0;
        }
        self.events.push(Event {
            tick,
            seq: self.next_seq,
            kind,
        });
        self.next_seq = self.next_seq.saturating_add(1);
    }

    /// Takes every event emitted since the last drain.
    pub fn drain(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// The events not yet drained.
    pub fn pending(&self) -> &[Event] {
        &self.events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ChoiceId;

    fn resolved(n: u64) -> EventKind {
        EventKind::ChoiceResolved {
            choice: ChoiceId(n),
            option: 0,
            by: ResolvedBy::Player,
        }
    }

    // [SIM-051] events stamp tick + seq; seq restarts per tick and survives a drain.
    #[test]
    fn seq_restarts_per_tick_and_survives_drain() {
        let mut buf = EventBuffer::default();
        buf.emit(Tick(1), resolved(1));
        buf.emit(Tick(1), resolved(2));
        let first = buf.drain();
        assert_eq!(
            first.iter().map(|e| (e.tick, e.seq)).collect::<Vec<_>>(),
            [(Tick(1), 0), (Tick(1), 1)]
        );
        buf.emit(Tick(1), resolved(3));
        buf.emit(Tick(2), resolved(4));
        let second = buf.drain();
        assert_eq!(
            second.iter().map(|e| (e.tick, e.seq)).collect::<Vec<_>>(),
            [(Tick(1), 2), (Tick(2), 0)]
        );
        assert!(buf.pending().is_empty());
    }

    // [SIM-051] events are serde data (JSON lines in the headless CLI).
    #[test]
    fn events_round_trip_through_json() {
        let mut buf = EventBuffer::default();
        buf.emit(Tick(7), resolved(9));
        let events = buf.drain();
        let json = serde_json::to_string(&events).unwrap();
        let back: Vec<Event> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, events);
    }
}
