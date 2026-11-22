//! Instance ids: spec 02 §3 (`[DOM-003]`). Monotonic counters in
//! `GameState`, allocated by the sim only, never reused.

use serde::{Deserialize, Serialize};

macro_rules! instance_id {
    ($($(#[$doc:meta])* $name:ident($int:ty);)*) => {$(
        $(#[$doc])*
        #[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[serde(transparent)]
        pub struct $name(pub $int);
    )*};
}

instance_id! {
    HeroId(u64);
    ItemInstanceId(u64);
    RunId(u64);
    ChoiceId(u64);
    /// An active guild mission (spec 07 §3.10, issue #61).
    MissionId(u64);
    /// Combat-local; allocated per combat, not by `IdCounters`.
    UnitId(u32);
}

/// The next id of each saved instance kind. Ids start at 1.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct IdCounters {
    pub(crate) next_hero: u64,
    pub(crate) next_item: u64,
    pub(crate) next_run: u64,
    pub(crate) next_choice: u64,
    /// Format 14 (issue #61); an older save starts it at 1.
    #[serde(default = "first_id")]
    pub(crate) next_mission: u64,
}

fn first_id() -> u64 {
    1
}

impl Default for IdCounters {
    fn default() -> Self {
        Self {
            next_hero: 1,
            next_item: 1,
            next_run: 1,
            next_choice: 1,
            next_mission: 1,
        }
    }
}

fn take(counter: &mut u64) -> u64 {
    let id = *counter;
    *counter = counter.saturating_add(1);
    id
}

impl IdCounters {
    pub fn hero(&mut self) -> HeroId {
        HeroId(take(&mut self.next_hero))
    }

    pub fn item(&mut self) -> ItemInstanceId {
        ItemInstanceId(take(&mut self.next_item))
    }

    /// The id the next `run()` returns, without taking it: the randoms
    /// of a run are generated (with `Origin::Random { run }`) just before
    /// the run takes its id.
    pub fn peek_run(&self) -> RunId {
        RunId(self.next_run)
    }

    pub fn run(&mut self) -> RunId {
        RunId(take(&mut self.next_run))
    }

    pub fn choice(&mut self) -> ChoiceId {
        ChoiceId(take(&mut self.next_choice))
    }

    pub fn mission(&mut self) -> MissionId {
        MissionId(take(&mut self.next_mission))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [DOM-003] ids are monotonic per kind and independent across kinds.
    #[test]
    fn ids_are_monotonic_and_never_reused() {
        let mut ids = IdCounters::default();
        assert_eq!(ids.hero(), HeroId(1));
        assert_eq!(ids.hero(), HeroId(2));
        assert_eq!(ids.run(), RunId(1));
        assert_eq!(ids.choice(), ChoiceId(1));
        assert_eq!(ids.item(), ItemInstanceId(1));
        assert_eq!(ids.hero(), HeroId(3));
    }
}
