use super::*;

fn draws(rng: &mut Rng, stream: Stream, n: usize) -> Vec<u32> {
    (0..n).map(|_| rng.roll_bp(stream, "test")).collect()
}

// [SIM-020] Drawing from `loot` does not change the `combat` sequence
// (spec 03 §4, spec 12 §3.3 stream isolation).
#[test]
fn streams_are_isolated() {
    let mut quiet = Rng::new(7);
    let mut noisy = Rng::new(7);
    let mut a = Vec::new();
    let mut b = Vec::new();
    for _ in 0..50 {
        a.push(quiet.roll_bp(Stream::Combat, "hit"));
        // Every other stream, every helper.
        for s in Stream::ALL.into_iter().filter(|&s| s != Stream::Combat) {
            noisy.roll_bp(s, "noise");
            noisy.range(s, "noise", 1u64..=u64::MAX);
            noisy.weighted(s, "noise", &[1, 2, 3]);
            noisy.shuffle(s, "noise", &mut [1, 2, 3, 4, 5]);
        }
        b.push(noisy.roll_bp(Stream::Combat, "hit"));
    }
    assert_eq!(a, b);
}

// [SIM-020] Each stream has its own sequence, and the master seed matters.
#[test]
fn streams_and_seeds_differ() {
    let mut rng = Rng::new(7);
    let seqs: Vec<_> = Stream::ALL.map(|s| draws(&mut rng, s, 8)).into();
    for (i, x) in seqs.iter().enumerate() {
        for y in &seqs[i + 1..] {
            assert_ne!(x, y);
        }
    }
    assert_ne!(
        draws(&mut Rng::new(7), Stream::Loot, 8),
        draws(&mut Rng::new(8), Stream::Loot, 8)
    );
    assert_ne!(run_seed(7, RunId(1)), run_seed(7, RunId(2)));
    assert_ne!(run_seed(7, RunId(1)), run_seed(8, RunId(1)));
}

// [SIM-020] A run replays in isolation: after `begin_run(run_seed)` the
// per-run streams depend only on the run seed, not on earlier draws; the
// global streams (`hero_gen`, `misc`) keep their sequence.
#[test]
fn begin_run_reseeds_only_per_run_streams() {
    let seed = run_seed(7, RunId(3));
    let mut fresh = Rng::new(7);
    let mut used = Rng::new(7);
    for s in Stream::ALL {
        draws(&mut used, s, 13);
    }
    let mut untouched = used.clone();
    fresh.begin_run(seed);
    used.begin_run(seed);
    // Another master seed, same run seed: same run.
    let mut other = Rng::new(99);
    other.begin_run(seed);
    for s in Stream::ALL {
        let u = draws(&mut used, s, 16);
        if s.per_run() {
            assert_eq!(u, draws(&mut fresh, s, 16), "{s:?}");
            assert_eq!(u, draws(&mut other, s, 16), "{s:?}");
        } else {
            assert_eq!(u, draws(&mut untouched, s, 16), "{s:?}");
        }
    }
    let per_run: Vec<_> = Stream::ALL.into_iter().filter(|s| s.per_run()).collect();
    assert_eq!(
        per_run,
        [
            Stream::Encounter,
            Stream::Combat,
            Stream::Loot,
            Stream::Boon,
            Stream::Event,
            Stream::LootRoll
        ]
    );
}

// [SIM-020] Known answers: the seeding formula and the generator are frozen.
// If this fails, every golden replay changes; do it only on purpose.
#[test]
fn known_answers() {
    let mut rng = Rng::new(20261030);
    let firsts: Vec<_> = Stream::ALL
        .into_iter()
        .map(|s| (s.name(), rng.roll_bp(s, "kat")))
        .collect();
    assert_eq!(firsts, KAT_FIRST_ROLLS);
    assert_eq!(run_seed(20261030, RunId(1)), KAT_RUN_SEED);
    rng.begin_run(KAT_RUN_SEED);
    assert_eq!(draws(&mut rng, Stream::Combat, 4), KAT_RUN_COMBAT);
}

const KAT_FIRST_ROLLS: [(&str, u32); 10] = [
    ("hero_gen", 2416),
    ("encounter", 1117),
    ("combat", 7052),
    ("loot", 864),
    ("boon", 488),
    ("event", 8612),
    ("misc", 8382),
    ("loot_roll", 3392),
    ("mission", 3778),
    ("ability", 7672),
];
const KAT_RUN_SEED: u64 = 3_802_485_841_673_367_102;
const KAT_RUN_COMBAT: [u32; 4] = [8752, 336, 9984, 329];

// [SIM-020] Saved streams continue exactly where they stopped.
#[test]
fn serde_round_trip_continues_sequences() {
    let mut rng = Rng::new(5);
    draws(&mut rng, Stream::Boon, 3);
    let json = serde_json::to_string(&rng).unwrap();
    let mut back: Rng = serde_json::from_str(&json).unwrap();
    assert_eq!(back, rng);
    for s in Stream::ALL {
        assert_eq!(draws(&mut back, s, 8), draws(&mut rng, s, 8));
    }
    // Keys are the spec 03 §4 names.
    for s in Stream::ALL {
        assert!(json.contains(&format!("\"{}\"", s.name())), "{json}");
    }
}

// [SIM-021] roll_bp is in 0..10000 and roughly uniform.
#[test]
fn roll_bp_bounds_and_spread() {
    let mut rng = Rng::new(1);
    let mut below_half = 0u32;
    for _ in 0..20_000 {
        let r = rng.roll_bp(Stream::Misc, "t");
        assert!(r < 10_000);
        below_half += u32::from(r < 5_000);
    }
    assert!((9_600..=10_400).contains(&below_half), "{below_half}");
}

// [SIM-021] range is inclusive at both ends, including the type extremes.
#[test]
fn range_is_inclusive() {
    let mut rng = Rng::new(2);
    let mut seen = [false; 5];
    for _ in 0..500 {
        let v = rng.range(Stream::Misc, "t", -2i32..=2);
        assert!((-2..=2).contains(&v));
        seen[usize::try_from(v + 2).unwrap()] = true;
    }
    assert_eq!(seen, [true; 5]);
    assert_eq!(rng.range(Stream::Misc, "t", 9u8..=9), 9);
    // Full-width ranges never panic or overflow.
    for _ in 0..100 {
        rng.range(Stream::Misc, "t", i64::MIN..=i64::MAX);
        rng.range(Stream::Misc, "t", 0u64..=u64::MAX);
        let v = rng.range(Stream::Misc, "t", u64::MAX - 1..=u64::MAX);
        assert!(v >= u64::MAX - 1);
        let w = rng.range(Stream::Misc, "t", i8::MIN..=i8::MIN + 1);
        assert!(w <= i8::MIN + 1);
    }
}

// [SIM-021] weighted respects the weights, never picks a zero weight, and
// returns None for an empty or all-zero table.
#[test]
fn weighted_follows_weights() {
    let mut rng = Rng::new(3);
    let mut counts = [0u32; 4];
    for _ in 0..40_000 {
        let i = rng.weighted(Stream::Loot, "t", &[1, 0, 3, 0]).unwrap();
        counts[i] += 1;
    }
    assert_eq!((counts[1], counts[3]), (0, 0));
    // Expect 10 000 / 30 000; allow ±3 %.
    assert!((9_700..=10_300).contains(&counts[0]), "{counts:?}");
    assert_eq!(rng.weighted(Stream::Loot, "t", &[]), None);
    assert_eq!(rng.weighted(Stream::Loot, "t", &[0, 0]), None);
    // Sums above u32 do not overflow.
    let i = rng
        .weighted(Stream::Loot, "t", &[u32::MAX, u32::MAX])
        .unwrap();
    assert!(i < 2);
}

// [SIM-021] shuffle permutes, and every position is reachable.
#[test]
fn shuffle_permutes() {
    let mut rng = Rng::new(4);
    let mut first = [0u32; 4];
    for _ in 0..4_000 {
        let mut v = [0u8, 1, 2, 3];
        rng.shuffle(Stream::Boon, "t", &mut v);
        let mut sorted = v;
        sorted.sort_unstable();
        assert_eq!(sorted, [0, 1, 2, 3]);
        first[usize::from(v[0])] += 1;
    }
    assert!(
        first.iter().all(|&c| (850..=1_150).contains(&c)),
        "{first:?}"
    );
    rng.shuffle::<u8>(Stream::Boon, "t", &mut []);
    rng.shuffle(Stream::Boon, "t", &mut [1]);
}

// [SIM-022] With `sim-trace`, every draw is logged as (stream, purpose,
// result); the trace is not game state.
#[cfg(feature = "sim-trace")]
#[test]
fn trace_attributes_every_draw() {
    let mut rng = Rng::new(6);
    let plain = rng.clone();
    let roll = rng.roll_bp(Stream::Combat, "crit");
    let pick = rng.weighted(Stream::Loot, "drop", &[0, 5]).unwrap();
    rng.shuffle(Stream::Boon, "offer", &mut [1, 2, 3]);
    let lvl = rng.range(Stream::HeroGen, "level", 10u8..=12);
    let trace = rng.drain_trace();
    let got: Vec<_> = trace.iter().map(|d| (d.stream, d.purpose)).collect();
    assert_eq!(
        got,
        [
            (Stream::Combat, "crit"),
            (Stream::Loot, "drop"),
            (Stream::Boon, "offer"),
            (Stream::Boon, "offer"),
            (Stream::HeroGen, "level"),
        ]
    );
    assert_eq!(trace[0].result, u64::from(roll));
    assert!(pick == 1 && trace[1].result < 5);
    assert_eq!(trace[4].result, u64::from(lvl - 10));
    assert!(rng.drain_trace().is_empty());
    // Equality and the hash ignore the trace.
    let mut a = plain.clone();
    let mut b = plain;
    a.roll_bp(Stream::Misc, "x");
    b.roll_bp(Stream::Misc, "x");
    b.drain_trace();
    assert_eq!(a, b);
    assert_eq!(crate::hash::digest(&a), crate::hash::digest(&b));
}

// [SIM-020] Saved form (spec 03 change log, 2026-10-30 item 4): a map from
// stream name to `{state, increment}`, nothing else.
#[test]
fn saved_form_is_name_to_state_map() {
    let v = serde_json::to_value(Rng::new(5)).unwrap();
    let map = v.as_object().expect("a map");
    let keys: Vec<_> = map.keys().map(String::as_str).collect();
    let mut names = Stream::ALL.map(Stream::name);
    names.sort_unstable();
    assert_eq!(keys, names);
    for g in map.values() {
        let g = g.as_object().unwrap();
        assert_eq!(g.len(), 2, "{g:?}");
        assert!(g["state"].is_u64() && g["increment"].as_u64().unwrap() % 2 == 1);
    }
}

// [SIM-020] A save without every stream is rejected at load instead of
// panicking at the first draw from the missing one.
#[test]
fn load_rejects_missing_stream() {
    let mut v = serde_json::to_value(Rng::new(5)).unwrap();
    v.as_object_mut().unwrap().remove("loot");
    let err = serde_json::from_value::<Rng>(v).unwrap_err();
    assert!(err.to_string().contains("loot"), "{err}");
}

// [SIM-020] An even increment is not a PCG generator (`state = increment = 0`
// yields 0 forever, so `roll_bp` would redraw forever); reject it at load.
#[test]
fn load_rejects_even_increment() {
    let mut v = serde_json::to_value(Rng::new(5)).unwrap();
    v["loot"] = serde_json::json!({"state": 0, "increment": 0});
    let err = serde_json::from_value::<Rng>(v).unwrap_err();
    assert!(err.to_string().contains("loot"), "{err}");
}
