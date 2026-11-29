//! Named RNG streams and the typed draw helpers: spec 03 §4. Tags: SIM-020,
//! SIM-021, SIM-022, ARCH-062.
//!
//! Every stream is a `Pcg32` seeded from `seed(root, stream name, counter)`
//! (blake3, little-endian inputs). At `Game::new` the root of every stream
//! is `master_seed`; [`Rng::begin_run`] reseeds the per-run streams from
//! `run_seed = hash(master_seed, run_id)`, so a run replays in isolation
//! whatever happened before it. `counter` is 0 for every seeding in v1; it
//! is in the formula so a later reseed of the same root (a migration, a
//! second seeding inside one run) gets a fresh sequence instead of a reused
//! one.
//!
//! The generators are private to this module. Every other module draws
//! through the helpers below, each of which takes a `purpose` so a draw can
//! be attributed (`[SIM-021]`, `[SIM-022]`); with the `sim-trace` feature
//! the helpers record `(stream, purpose, result)` in [`Rng::drain_trace`].
//! Raw `rand_core` draws and every way to seed, rebuild, or jump a generator
//! are banned in `clippy.toml` (probes in `tests/lint-fence/rand_*.rs`);
//! only the four functions here that need them carry an `allow`.
//!
//! Draws are unbiased (rejection sampling) and use integers only, so they
//! are identical on every target.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use rand_core::Rng as _;
use rand_pcg::Pcg32;
use serde::{Deserialize, Serialize};

use crate::state::RunId;

/// The v1 streams (spec 03 §4). A new stream gets a new name; names are
/// never reused (spec 03 §13), since the name is part of the seed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Stream {
    HeroGen,
    Encounter,
    Combat,
    Loot,
    Boon,
    Event,
    Misc,
    /// Boss loot rolls (spec 08 §3.7, issue #7, save format 11): per run.
    LootRoll,
    /// Guild missions: the board, outcomes and rewards (spec 07 §3.10,
    /// issue #61, save format 14). Not per run.
    Mission,
    /// Learned abilities and their qualities (spec 05 §5.3, issue #68, save
    /// format 15). Not per run.
    Ability,
}

impl Stream {
    pub const ALL: [Stream; 10] = [
        Stream::HeroGen,
        Stream::Encounter,
        Stream::Combat,
        Stream::Loot,
        Stream::Boon,
        Stream::Event,
        Stream::Misc,
        Stream::LootRoll,
        Stream::Mission,
        Stream::Ability,
    ];

    /// The name in spec 03 §4; also the seed input and the save key.
    pub fn name(self) -> &'static str {
        match self {
            Stream::HeroGen => "hero_gen",
            Stream::Encounter => "encounter",
            Stream::Combat => "combat",
            Stream::Loot => "loot",
            Stream::Boon => "boon",
            Stream::Event => "event",
            Stream::Misc => "misc",
            Stream::LootRoll => "loot_roll",
            Stream::Mission => "mission",
            Stream::Ability => "ability",
        }
    }

    /// Reseeded from the run seed when a run starts (`[SIM-020]`).
    pub fn per_run(self) -> bool {
        matches!(
            self,
            Stream::Encounter
                | Stream::Combat
                | Stream::Loot
                | Stream::Boon
                | Stream::Event
                | Stream::LootRoll
        )
    }
}

/// blake3 key-derivation contexts; changing one changes every sequence.
const STREAM_CONTEXT: &str = "wow-dungeon-idle 2026-10-30 rng stream seed v1";
const RUN_CONTEXT: &str = "wow-dungeon-idle 2026-10-30 rng run seed v1";

/// `hash(root, stream_name, counter)` → a seeded generator (`[SIM-020]`).
#[allow(
    clippy::disallowed_methods,
    reason = "the one place that seeds or calls the raw generator [SIM-021]"
)]
fn seed_stream(root: u64, stream: Stream, counter: u64) -> Pcg32 {
    let mut h = blake3::Hasher::new_derive_key(STREAM_CONTEXT);
    h.update(&root.to_le_bytes());
    h.update(stream.name().as_bytes());
    h.update(&[0]);
    h.update(&counter.to_le_bytes());
    let out = h.finalize();
    let b = out.as_bytes();
    Pcg32::new(le_u64(&b[0..8]), le_u64(&b[8..16]))
}

/// `stream`'s saved form as freshly seeded from `root` (counter 0), for a
/// save migration that adds a stream (spec 11 format 11).
pub fn fresh_saved(root: u64, stream: Stream) -> SavedStream {
    let g = seed_stream(root, stream, 0);
    SavedStream {
        state: g.state(),
        increment: (g.stream() << 1) | 1,
    }
}

/// `run_seed = hash(master_seed, run_id)` (spec 03 §4); stored on the run
/// (spec 02 §4.6 `Run.seed`).
pub fn run_seed(master_seed: u64, run: RunId) -> u64 {
    let mut h = blake3::Hasher::new_derive_key(RUN_CONTEXT);
    h.update(&master_seed.to_le_bytes());
    h.update(&run.0.to_le_bytes());
    le_u64(&h.finalize().as_bytes()[0..8])
}

fn le_u64(bytes: &[u8]) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(bytes);
    u64::from_le_bytes(a)
}

/// All streams of one game (`GameState.rng`). Saved and hashed as a map from
/// stream name to [`SavedStream`]; the trace is not saved. Loading checks
/// that every stream is present and valid, so a draw never finds one
/// missing or degenerate.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(into = "BTreeMap<Stream, SavedStream>")]
#[serde(try_from = "BTreeMap<Stream, SavedStream>")]
pub struct Rng {
    streams: BTreeMap<Stream, Pcg32>,
    #[cfg(feature = "sim-trace")]
    trace: Trace,
}

/// One saved stream: the PCG state and its increment (always odd).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedStream {
    pub state: u64,
    pub increment: u64,
}

/// Why a saved `GameState.rng` was rejected.
#[derive(thiserror::Error, Debug, PartialEq, Eq)]
pub enum RngLoadError {
    #[error("rng: stream `{0}` is missing")]
    MissingStream(&'static str),
    #[error("rng: stream `{0}` has an even increment, which is not a PCG generator")]
    EvenIncrement(&'static str),
}

impl From<Rng> for BTreeMap<Stream, SavedStream> {
    fn from(rng: Rng) -> Self {
        rng.streams
            .into_iter()
            .map(|(s, g)| {
                let saved = SavedStream {
                    state: g.state(),
                    // `from_state` stores `stream << 1 | 1`; every Pcg32 has
                    // an odd increment, so this is the stored one.
                    increment: (g.stream() << 1) | 1,
                };
                (s, saved)
            })
            .collect()
    }
}

impl TryFrom<BTreeMap<Stream, SavedStream>> for Rng {
    type Error = RngLoadError;

    #[allow(
        clippy::disallowed_methods,
        reason = "the one place that rebuilds a saved generator [SIM-020]"
    )]
    fn try_from(saved: BTreeMap<Stream, SavedStream>) -> Result<Self, Self::Error> {
        let mut streams = BTreeMap::new();
        for s in Stream::ALL {
            let g = saved.get(&s).ok_or(RngLoadError::MissingStream(s.name()))?;
            if g.increment % 2 == 0 {
                return Err(RngLoadError::EvenIncrement(s.name()));
            }
            // Exact rebuild: `from_state` does not step, and stores
            // `(increment >> 1) << 1 | 1 == increment`.
            streams.insert(s, Pcg32::from_state(g.state, g.increment >> 1));
        }
        Ok(Self {
            streams,
            #[cfg(feature = "sim-trace")]
            trace: Trace::default(),
        })
    }
}

impl Rng {
    /// Every stream seeded from `master_seed`.
    pub fn new(master_seed: u64) -> Self {
        Self {
            streams: Stream::ALL
                .into_iter()
                .map(|s| (s, seed_stream(master_seed, s, 0)))
                .collect(),
            #[cfg(feature = "sim-trace")]
            trace: Trace::default(),
        }
    }

    /// Reseeds the per-run streams from `run_seed`; `hero_gen` and `misc`
    /// carry on (`[SIM-020]`).
    pub fn begin_run(&mut self, run_seed: u64) {
        for s in Stream::ALL.into_iter().filter(|s| s.per_run()) {
            self.streams.insert(s, seed_stream(run_seed, s, 0));
        }
    }

    fn gen_mut(&mut self, stream: Stream) -> &mut Pcg32 {
        self.streams
            .get_mut(&stream)
            .expect("Rng::new seeds every stream")
    }

    /// Uniform in `0..n` (`n >= 1`), without modulo bias: values below
    /// `2^bits mod n` are redrawn.
    #[allow(
        clippy::disallowed_methods,
        reason = "the one place that seeds or calls the raw generator [SIM-021]"
    )]
    fn below(&mut self, stream: Stream, n: u64) -> u64 {
        assert!(n >= 1, "empty draw range");
        let g = self.gen_mut(stream);
        if let Ok(n32) = u32::try_from(n) {
            let threshold = n32.wrapping_neg() % n32;
            loop {
                let x = g.next_u32();
                if x >= threshold {
                    return u64::from(x % n32);
                }
            }
        }
        let threshold = n.wrapping_neg() % n;
        loop {
            let x = g.next_u64();
            if x >= threshold {
                return x % n;
            }
        }
    }

    #[cfg_attr(not(feature = "sim-trace"), allow(unused_variables))]
    fn record(&mut self, stream: Stream, purpose: &'static str, result: u64) {
        #[cfg(feature = "sim-trace")]
        self.trace.0.push(Draw {
            stream,
            purpose,
            result,
        });
    }

    /// A basis-point roll in `0..10000`; `roll_bp(..) < chance_bp` succeeds
    /// with probability `chance_bp / 10000`.
    pub fn roll_bp(&mut self, stream: Stream, purpose: &'static str) -> u32 {
        let r = self.below(stream, 10_000);
        self.record(stream, purpose, r);
        u32::try_from(r).expect("below 10000")
    }

    /// Uniform in `lo..=hi`. Panics if `lo > hi`.
    #[allow(
        clippy::disallowed_methods,
        reason = "the one place that seeds or calls the raw generator [SIM-021]"
    )]
    pub fn range<T: RangeInt>(
        &mut self,
        stream: Stream,
        purpose: &'static str,
        range: RangeInclusive<T>,
    ) -> T {
        let (lo, hi) = range.into_inner();
        assert!(lo <= hi, "range: lo > hi");
        let span = hi.offset_from(lo);
        let offset = if span == u64::MAX {
            let g = self.gen_mut(stream);
            g.next_u64()
        } else {
            self.below(stream, span + 1)
        };
        self.record(stream, purpose, offset);
        lo.add_offset(offset)
    }

    /// An index picked with probability `weights[i] / sum`. `None` when the
    /// weights are empty or sum to 0 (content validation rejects both for
    /// authored tables).
    pub fn weighted(
        &mut self,
        stream: Stream,
        purpose: &'static str,
        weights: &[u32],
    ) -> Option<usize> {
        let total: u64 = weights.iter().map(|&w| u64::from(w)).sum();
        if total == 0 {
            return None;
        }
        let mut r = self.below(stream, total);
        self.record(stream, purpose, r);
        for (i, &w) in weights.iter().enumerate() {
            let w = u64::from(w);
            if r < w {
                return Some(i);
            }
            r -= w;
        }
        unreachable!("r < total")
    }

    /// Fisher–Yates, from the back; one draw per position above 0.
    pub fn shuffle<T>(&mut self, stream: Stream, purpose: &'static str, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(stream, i as u64 + 1);
            self.record(stream, purpose, j);
            items.swap(i, usize::try_from(j).expect("j <= i"));
        }
    }

    /// Every draw since the last drain, in order (`[SIM-022]`).
    #[cfg(feature = "sim-trace")]
    pub fn drain_trace(&mut self) -> Vec<Draw> {
        std::mem::take(&mut self.trace.0)
    }
}

/// An integer type `range` can draw. Values map to `u64` offsets from
/// `lo`, so the result does not depend on the platform's word size.
pub trait RangeInt: Copy + Ord {
    /// `self - lo` as an unsigned distance.
    fn offset_from(self, lo: Self) -> u64;
    /// `self + offset`, where the result is known to be in range.
    fn add_offset(self, offset: u64) -> Self;
}

macro_rules! range_int {
    ($($t:ty => $u:ty),*) => {$(
        impl RangeInt for $t {
            fn offset_from(self, lo: Self) -> u64 {
                (self as $u).wrapping_sub(lo as $u) as u64
            }
            fn add_offset(self, offset: u64) -> Self {
                (self as $u).wrapping_add(offset as $u) as $t
            }
        }
    )*};
}

range_int!(u8 => u8, u16 => u16, u32 => u32, u64 => u64, usize => usize,
           i8 => u8, i16 => u16, i32 => u32, i64 => u64);

/// One recorded draw (`[SIM-022]`). `result` is what the helper drew: the
/// roll for `roll_bp`, the offset from `lo` for `range`, the unit picked
/// within the total weight for `weighted`, the swap index for `shuffle`.
#[cfg(feature = "sim-trace")]
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Draw {
    pub stream: Stream,
    pub purpose: &'static str,
    pub result: u64,
}

/// The trace buffer. It is diagnostics, not game state: it never takes part
/// in equality (or, being `serde(skip)`, in saves and hashes).
#[cfg(feature = "sim-trace")]
#[derive(Clone, Debug, Default)]
struct Trace(Vec<Draw>);

#[cfg(feature = "sim-trace")]
impl PartialEq for Trace {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests;
