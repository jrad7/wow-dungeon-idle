//! Guild and recruits: spec 07. Hero generation ([`generate`], task
//! 1.6.1); the guild's founding and the created hero ([`creation`]),
//! roster cap, dismiss and rename ([`roster`], task 1.6.2); the invite and
//! the offline recruit queue ([`invite`], task 1.6.3); the mission board
//! and guild missions ([`missions`], issue #61).

pub(crate) mod creation;
pub(crate) mod generate;
pub(crate) mod invite;
pub(crate) mod missions;
pub(crate) mod roster;

#[cfg(test)]
mod invite_tests;
#[cfg(test)]
mod missions_tests;
#[cfg(test)]
mod roster_tests;
#[cfg(test)]
mod tests;
