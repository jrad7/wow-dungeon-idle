//! Dense content keys: spec 02 §3 (`[DOM-002]`).
//!
//! The loader interns every content id to a `u32` key per kind, in sorted
//! id order, so a key does not depend on which file a definition lives in
//! (`[CONTENT-001]`). Runtime code holds keys; saves hold id strings
//! (`[DOM-004]`), so keys deliberately have no serde impls (`[DOM-031]`).

use std::fmt;
use std::marker::PhantomData;

use crate::id::{Kind, kind};

/// A dense handle to a definition of kind `K` inside one `ContentDb`.
pub struct Key<K: Kind> {
    index: u32,
    kind: PhantomData<fn() -> K>,
}

impl<K: Kind> Key<K> {
    pub(crate) fn new(index: u32) -> Self {
        Self {
            index,
            kind: PhantomData,
        }
    }

    /// The dense index, `0..table.len()`.
    pub fn index(self) -> u32 {
        self.index
    }

    pub(crate) fn usize(self) -> usize {
        self.index as usize
    }
}

impl<K: Kind> Clone for Key<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K: Kind> Copy for Key<K> {}

impl<K: Kind> PartialEq for Key<K> {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index
    }
}

impl<K: Kind> Eq for Key<K> {}

impl<K: Kind> PartialOrd for Key<K> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<K: Kind> Ord for Key<K> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.index.cmp(&other.index)
    }
}

impl<K: Kind> std::hash::Hash for Key<K> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.index.hash(state);
    }
}

impl<K: Kind> fmt::Debug for Key<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", K::PREFIX, self.index)
    }
}

pub type ClassKey = Key<kind::Class>;
pub type SpecKey = Key<kind::Spec>;
pub type RaceKey = Key<kind::Race>;
pub type AbilityKey = Key<kind::Ability>;
pub type AuraKey = Key<kind::Aura>;
pub type GambitListKey = Key<kind::GambitList>;
pub type TraitKey = Key<kind::Trait>;
pub type BoonKey = Key<kind::Boon>;
pub type ModifierKey = Key<kind::Modifier>;
pub type TalentKey = Key<kind::Talent>;
pub type PolicyKey = Key<kind::Policy>;
pub type NamesKey = Key<kind::Names>;
pub type DungeonKey = Key<kind::Dungeon>;
pub type PackKey = Key<kind::Pack>;
pub type EventKey = Key<kind::Event>;
pub type CreatureKey = Key<kind::Creature>;
pub type LootTableKey = Key<kind::Loot>;
pub type ItemKey = Key<kind::Item>;
pub type MissionDefKey = Key<kind::Mission>;
