//! `Game::check_invariants` (spec 12 §3.2, `[TEST-010]`): state rules the
//! property tests check after every command and tick. Compiled in tests
//! and behind the `sim-debug` feature; reads the state, changes nothing.
//!
//! Rows checked so far: INV-CHOICE. The other §3.2 rows are task 1.2.7.

use crate::state::{GameState, RunPhase};

/// One broken invariant: its spec 12 §3.2 row id and what was seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub invariant: &'static str,
    pub detail: String,
}

/// Every violation in `state`, in row order.
pub(crate) fn check(state: &GameState) -> Vec<Violation> {
    let mut out = Vec::new();
    choice(state, &mut out);
    out
}

/// INV-CHOICE: `RunPhase::AwaitingChoice(id)` and `pending_choice` name
/// the same choice. A run waits on a choice exactly when one is pending
/// and the run has not finished (a summary choice leaves it `Finished`,
/// spec 06 §3.9); the paused tick reads one and `phase()` the other.
fn choice(state: &GameState, out: &mut Vec<Violation>) {
    let pending = state.pending_choice.as_ref().map(|c| c.id);
    let Some(run) = state.run.as_ref() else {
        return;
    };
    let ok = match (&run.phase, pending) {
        (RunPhase::AwaitingChoice(id), Some(p)) => *id == p,
        (RunPhase::AwaitingChoice(_), None) => false,
        (RunPhase::Finished(_), _) | (_, None) => true,
        (_, Some(_)) => false,
    };
    if !ok {
        out.push(Violation {
            invariant: "INV-CHOICE",
            detail: format!("run phase {:?} with pending choice {pending:?}", run.phase),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{ChoiceId, Phase};
    use crate::tests::{game, put_in};

    // [TEST-010] INV-CHOICE holds in every phase `put_in` builds and fires
    // on each way the two ids can disagree.
    #[test]
    fn choice_ids_must_agree() {
        for phase in Phase::ALL {
            let mut g = game();
            put_in(&mut g, phase);
            assert_eq!(g.check_invariants(), vec![], "{phase:?}");
        }
        let broken = |f: fn(&mut GameState)| {
            let mut g = game();
            put_in(&mut g, Phase::AwaitingChoice);
            f(&mut g.state);
            g.check_invariants()
                .into_iter()
                .map(|v| v.invariant)
                .collect::<Vec<_>>()
        };
        // The run waits on a choice nobody can answer.
        assert_eq!(broken(|s| s.pending_choice = None), ["INV-CHOICE"]);
        // The ids differ.
        assert_eq!(
            broken(|s| s.run.as_mut().unwrap().phase = RunPhase::AwaitingChoice(ChoiceId(9))),
            ["INV-CHOICE"]
        );
        // A choice is pending but the run walks on.
        assert_eq!(
            broken(|s| s.run.as_mut().unwrap().phase = RunPhase::Walking),
            ["INV-CHOICE"]
        );
    }
}
