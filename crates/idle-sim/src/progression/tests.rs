//! Spec 08 §3.1–§3.2 tests (task 1.5.2): the XP formula over a grid,
//! level-ups with carry, talent tiers, and the cap.

use idle_content::run::Classification::{self, Boss, Elite, Normal};
use idle_content::tuning::ProgressionTuning;

use super::{XpKill, award, award_kills, gain, kill_xp};
use crate::events::{EventBuffer, EventKind};
use crate::state::{PartyMember, Tick};

fn tuning() -> ProgressionTuning {
    crate::tests::content().tuning().progression.clone()
}

fn kill(level: u8, class: Classification, creature_mult_bp: u32, pack_mult_bp: u32) -> XpKill {
    XpKill {
        level,
        class,
        creature_mult_bp,
        pack_mult_bp,
    }
}

fn member(level: u8, xp: u64) -> PartyMember {
    {
        let mut hero = crate::state::Hero::stand_in("spec:mage.fire", level);
        hero.xp = xp;
        PartyMember::new(hero, false)
    }
}

// [PROG-001] [PROG-070] The §3.1 formula over a grid of (hero level,
// creature level, classification, pack and run multipliers), with the
// integers worked by hand from `tuning/progression.json` (45 + 5/level,
// gray 5..10, elite ×2, boss ×5). Done (1.5.5): ADR-0019 item 4, a
// creature's `xp_mult_bp` of 20000 doubles its XP (120 → 240).
#[test]
fn xp_formula_grid() {
    let t = tuning();
    #[rustfmt::skip]
    let grid: &[(u8, u8, Classification, u32, u32, u32, u64)] = &[
        // hero, creature, class, creature mult, pack, run, xp
        (13, 13, Normal, 10_000, 10_000, 10_000, 110),   // 45 + 65
        (10, 16, Normal, 10_000, 10_000, 10_000, 125),   // below the creature: full
        (18, 13, Normal, 10_000, 10_000, 10_000, 110),   // diff 5 = soft: full
        (24, 18, Normal, 10_000, 10_000, 10_000, 108),   // spec example: 135 × 8000
        (23, 14, Normal, 10_000, 10_000, 10_000, 23),    // diff 9: 115 × 2000
        (24, 14, Normal, 10_000, 10_000, 10_000, 0),     // diff 10 = hard: 0
        (25, 14, Normal, 10_000, 10_000, 10_000, 0),     // past hard: 0
        (15, 15, Elite, 10_000, 10_000, 10_000, 240),
        (15, 16, Boss, 10_000, 10_000, 10_000, 625),
        (15, 15, Elite, 10_000, 15_000, 11_500, 414),    // 240 → 360 → 414
        // Truncation at each step: 120 × 6000 → 72, ×2 → 144,
        // ×1.2345 → 177 (177.77), ×1.05 → 185 (185.85); one step would be 186.
        (22, 15, Elite, 10_000, 12_345, 10_500, 185),
        (1, 1, Normal, 10_000, 10_000, 10_000, 50),
        // ADR-0019: `CreatureDef.xp_mult_bp` after the class: 120 × 2 = 240.
        (15, 15, Normal, 20_000, 10_000, 10_000, 240),
        // 72 → ×2 144 → ×1.5 216 → ×1.2345 266 → ×1.05 279.
        (22, 15, Elite, 15_000, 12_345, 10_500, 279),
    ];
    for &(hero, creature, class, mult, pack, run, want) in grid {
        assert_eq!(
            kill_xp(&t, hero, kill(creature, class, mult, pack), run),
            want,
            "hero {hero} vs {creature} {class:?} creature {mult} pack {pack} run {run}"
        );
    }
}

// [PROG-003] One gain can cross several levels: the threshold of each is
// subtracted, the rest carries, and a talent-tier level queues its tier.
#[test]
fn multi_level_gain_carries_and_queues_tiers() {
    let t = tuning();
    let mut m = member(9, 6000);
    // 6000 + 9100 = 15100: −6500 (9 → 10), −7600 (10 → 11), 1000 left.
    let g = gain(&t, &mut m.hero, 9100);
    assert_eq!((m.hero.level, m.hero.xp), (11, 1000));
    assert_eq!(g.levels, vec![10, 11]);
    assert_eq!(g.tiers, vec![10]);
    assert_eq!(m.hero.pending_talent_tiers, vec![10]);
    assert_eq!(g.amount, 9100);

    // Exactly the threshold levels up with nothing left.
    let mut m = member(1, 0);
    let g = gain(&t, &mut m.hero, 400);
    assert_eq!((m.hero.level, m.hero.xp, g.levels), (2, 0, vec![2]));
    // Short of it: no level.
    let g = gain(&t, &mut m.hero, 899);
    assert_eq!((m.hero.level, m.hero.xp), (2, 899));
    assert!(g.levels.is_empty());
}

// [PROG-002] Reaching the cap discards the overflow; at the cap nothing is
// gained and the event still says so with `amount: 0`.
#[test]
fn cap_discards_xp_and_still_reports() {
    let t = tuning();
    let cap = t.level_cap;
    let mut m = member(cap - 1, u64::from(t.xp_to_next[usize::from(cap) - 2]) - 700);
    let g = gain(&t, &mut m.hero, 5_000);
    assert_eq!((m.hero.level, m.hero.xp), (cap, 0));
    assert_eq!(g.levels, vec![cap]);
    // A tier at the cap is pending once the hero reaches it (none while a raised cap has no
    // tier yet, issue #31).
    let tiers: Vec<u8> = t
        .talent_tiers
        .iter()
        .copied()
        .filter(|&l| l == cap)
        .collect();
    assert_eq!(m.hero.pending_talent_tiers, tiers);

    let mut events = EventBuffer::default();
    award(
        &mut events,
        Tick(3),
        &crate::tests::content(),
        &mut crate::rng::Rng::new(1),
        2,
        &mut m,
        700,
    );
    assert_eq!((m.hero.level, m.hero.xp), (cap, 0));
    let kinds: Vec<_> = events.drain().into_iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        vec![EventKind::XpGained {
            slot: 2,
            hero: None,
            amount: 0,
            level_up: None
        }]
    );
}

// [PROG-003] `award` emits one `XpGained` per level crossed, in order, the
// first with the whole amount, each tier level followed by its
// `TalentTierUnlocked`.
#[test]
fn award_emits_one_event_per_level() {
    let mut m = member(9, 6000);
    let mut events = EventBuffer::default();
    award(
        &mut events,
        Tick(1),
        &crate::tests::content(),
        &mut crate::rng::Rng::new(1),
        4,
        &mut m,
        9100,
    );
    let kinds: Vec<_> = events.drain().into_iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        vec![
            EventKind::XpGained {
                slot: 4,
                hero: None,
                amount: 9100,
                level_up: Some(10)
            },
            EventKind::TalentTierUnlocked {
                slot: 4,
                hero: None,
                tier: 10
            },
            EventKind::XpGained {
                slot: 4,
                hero: None,
                amount: 0,
                level_up: Some(11)
            },
        ]
    );

    let mut m = member(5, 0);
    award(
        &mut events,
        Tick(2),
        &crate::tests::content(),
        &mut crate::rng::Rng::new(1),
        0,
        &mut m,
        100,
    );
    let kinds: Vec<_> = events.drain().into_iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        vec![EventKind::XpGained {
            slot: 0,
            hero: None,
            amount: 100,
            level_up: None
        }]
    );
    assert_eq!(m.hero.xp, 100);
}

// [PROG-002] Reaching the cap part-way through a gain reports only the XP
// that counted: a hero 700 short of the cap gains 1000, 700 of it reaches the
// cap and the other 300 is discarded.
#[test]
fn reaching_the_cap_reports_only_counted_xp() {
    let t = tuning();
    let cap = t.level_cap;
    let mut m = member(cap - 1, u64::from(t.xp_to_next[usize::from(cap) - 2]) - 700);
    let g = gain(&t, &mut m.hero, 1_000);
    assert_eq!((m.hero.level, m.hero.xp), (cap, 0));
    assert_eq!(g.amount, 700);
}

// [PROG-001] [PROG-003] XP applies kill by kill: once a kill levels the
// hero, later kills in the same fight use the new level's gray scale.
// Level 15, 1000 short of 16, kills twelve level-10 normals (95 each at
// diff 5): the 11th crosses (1045), the 12th at level 16 (diff 6) gives
// 76, not 95. Still one event set per fight.
#[test]
fn xp_applies_kill_by_kill() {
    let t = tuning();
    let need = u64::from(t.xp_to_next[14]);
    let mut m = member(15, need - 1000);
    let kills = vec![kill(10, Normal, 10_000, 10_000); 12];
    let mut events = EventBuffer::default();
    award_kills(
        &mut events,
        Tick(1),
        &crate::tests::content(),
        &mut crate::rng::Rng::new(1),
        0,
        &mut m,
        &kills,
        10_000,
    );
    assert_eq!(m.hero.level, 16);
    // 11 × 95 = 1045 crosses with 45 over; kill 12 adds 76.
    assert_eq!(m.hero.xp, 45 + 76);
    let kinds: Vec<_> = events.drain().into_iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        vec![EventKind::XpGained {
            slot: 0,
            hero: None,
            amount: 11 * 95 + 76,
            level_up: Some(16)
        }]
    );
}

// [PROG-070] Absurd tuning saturates instead of overflowing (no panic on
// content input, DEVELOPMENT §3.1).
#[test]
fn kill_xp_saturates_on_huge_tuning() {
    let mut t = tuning();
    t.xp_base_per_level = u32::MAX;
    t.boss_mult_bp = u32::MAX;
    let xp = kill_xp(&t, 60, kill(60, Boss, u32::MAX, u32::MAX), u32::MAX);
    assert!(xp > 0);
}

// [PROG-002] a capped hero needs nothing: no XP bar to fill.
#[test]
fn xp_next_is_zero_at_the_cap() {
    let t = tuning();
    assert_eq!(super::xp_next(&t, t.level_cap), 0);
    assert_eq!(super::xp_next(&t, t.level_cap + 1), 0);
    assert_eq!(super::xp_next(&t, 13), u64::from(t.xp_to_next[12]));
    assert_eq!(super::xp_next(&t, 1), u64::from(t.xp_to_next[0]));
}
