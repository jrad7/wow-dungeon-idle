//! Guild and recruits: spec 07. Hero generation ([`generate`], task
//! 1.6.1); the guild's founding and the created hero ([`creation`]),
//! roster cap, dismiss and rename ([`roster`], task 1.6.2); invites with
//! 1.6.3.

pub(crate) mod creation;
pub(crate) mod generate;
pub(crate) mod roster;

#[cfg(test)]
mod roster_tests;
#[cfg(test)]
mod tests;
