//! Spec 07 §3.4 tests (task 1.6.1): hero generation over 10 000 parties
//! (role fill, rarity distribution, traits, levels, names, faction), the
//! pinned output for fixed seeds, and `StartRun` building the party.

use std::collections::{BTreeMap, BTreeSet};

use idle_content::ContentDb;
use idle_content::common::{Faction, Rarity, Role};
use idle_content::guild::TraitPool;
use idle_content::id::{DungeonId, ModifierId, kind};
use idle_content::key::DungeonKey;

use super::generate::{GenContext, generate_heroes};
use crate::rng::Rng;
use crate::state::{Guild, Hero, HeroId, IdCounters, Origin, RunId, Tick};
use crate::tests::content;
use crate::{Command, CommandError, EventKind, Game};

const RFC: &str = "dungeon:ragefire_chasm";

fn rfc(db: &ContentDb) -> DungeonKey {
    db.key(&DungeonId::new(RFC).unwrap()).unwrap()
}

fn role(db: &ContentDb, h: &Hero) -> Role {
    db.by_id(&h.spec).unwrap().role
}

/// A guild hero of `spec` at `level` (the stand-in, with a fresh id).
fn chosen(spec: &str, level: u8, id: u64) -> Hero {
    let mut h = Hero::stand_in(spec, level);
    h.id = HeroId(id);
    h.name = format!("Chosen{}", char::from(b'a' + u8::try_from(id).unwrap()));
    h.faction = Faction::Horde;
    h
}

fn generate(
    db: &ContentDb,
    rng: &mut Rng,
    ids: &mut IdCounters,
    faction: Faction,
    chosen: &[&Hero],
) -> Vec<Hero> {
    let gx = GenContext {
        faction,
        chosen,
        fallback_level: 13,
        level_range: db.get(rfc(db)).level_range,
        taken_names: chosen.iter().map(|h| h.name.to_lowercase()).collect(),
        origin: Origin::Random { run: RunId(9) },
        tick: Tick(5),
        forced_specs: &[],
    };
    let count = u8::try_from(5 - chosen.len()).unwrap();
    generate_heroes(db, rng, ids, gx, count)
}

/// `[GUILD-012]` / `[GUILD-013]` / `[GUILD-003]` for one hero.
fn check_hero(db: &ContentDb, h: &Hero, faction: Faction, base: u8) {
    let gt = &db.tuning().guild;
    let race = db.by_id(&h.race).unwrap();
    let class = db.by_id(&h.class).unwrap();
    let spec = db.by_id(&h.spec).unwrap();
    assert_eq!(h.faction, faction);
    assert_eq!(race.faction, faction, "[GUILD-003]");
    assert!(race.allowed_classes.contains(&h.class));
    assert!(class.specs.iter().any(|s| s.id == h.spec));
    let [lo, hi] = db.by_id(&DungeonId::new(RFC).unwrap()).unwrap().level_range;
    assert!((lo..=hi).contains(&h.level), "[GUILD-012] {}", h.level);
    assert!(
        h.level.abs_diff(base.clamp(lo, hi)) <= gt.level_jitter,
        "[GUILD-012] {} vs base {base}",
        h.level
    );
    // Racial first, then exactly traits_by_rarity, exclusive groups apart.
    assert_eq!(Some(&h.traits[0]), race.racial_trait.as_ref());
    let rest: Vec<_> = h.traits[1..].iter().map(|t| db.by_id(t).unwrap()).collect();
    assert_eq!(rest.len(), usize::from(*gt.traits_by_rarity.get(h.rarity)));
    let groups: BTreeSet<_> = h
        .traits
        .iter()
        .map(|t| db.by_id(t).unwrap().exclusive_group.clone())
        .collect();
    assert_eq!(
        groups.len(),
        h.traits.len(),
        "exclusive groups {:?}",
        h.traits
    );
    let resource = spec.resource.unwrap_or(class.resource);
    for (i, t) in rest.iter().enumerate() {
        assert_ne!(t.pool, TraitPool::Racial);
        if h.rarity < Rarity::Rare {
            assert_eq!(t.pool, TraitPool::Common, "{}", t.id);
        }
        if h.rarity == Rarity::Epic && i == 0 {
            assert_eq!(t.pool, TraitPool::Rare, "an Epic's first trait is rare");
        }
        let f = &t.filter;
        assert!(f.roles.as_ref().is_none_or(|r| r.contains(&spec.role)));
        assert!(f.classes.as_ref().is_none_or(|c| c.contains(&h.class)));
        assert!(f.resources.as_ref().is_none_or(|r| r.contains(&resource)));
    }
    assert_eq!(h.origin, Origin::Random { run: RunId(9) });
    assert_eq!(h.xp, 0);
    assert!(h.pending_talent_tiers.is_empty());
    for t in &h.talents {
        let def = db.by_id(&t.talent).unwrap();
        assert!(spec.default_talents.contains(&t.talent) && def.tier <= h.level);
        assert_eq!(t.tier, def.tier);
    }
    let a = h.appearance;
    assert!(a.gender < race.appearance_ranges.gender());
    let r = race.appearance_ranges.for_gender(a.gender);
    assert!(a.skin < r.skin && a.face < r.face);
    assert!(a.hair_style < r.hair_style && a.hair_color < r.hair_color);
    assert!(a.facial_feature < r.facial_feature);
    assert!(idle_content::guild::is_valid_name(&h.name, &gt.name_rules));
}

// [GUILD-011] [GUILD-012] [GUILD-013] [GUILD-003] [GUILD-015] [GUILD-010]
// 10 000 generated parties over the chosen shapes of spec 07 §8 (none,
// tank only, tank + healer, 4 dps, two tanks) and both factions: the first
// randoms fill the missing tank, then healer, so every party with the room
// has both (4 dps leave one slot: it gets the tank); every random after that
// is DPS, so randoms never add a second tank or healer (issue #42), and two
// chosen tanks get healer, DPS, DPS. Every hero passes the per-hero rules,
// names are unique in the party, and rarities land within ±1% of their
// weights.
#[test]
fn ten_thousand_parties() {
    let db = content();
    let tank = chosen("spec:warrior.protection", 14, 1);
    let healer = chosen("spec:priest.holy", 12, 2);
    let dps: Vec<Hero> = (3..7).map(|i| chosen("spec:mage.fire", 15, i)).collect();
    let tank2 = chosen("spec:warrior.protection", 14, 7);
    let shapes: Vec<Vec<&Hero>> = vec![
        vec![],
        vec![&tank],
        vec![&tank, &healer],
        dps.iter().collect(),
        vec![&tank, &tank2],
    ];
    let mut rng = Rng::new(42);
    let mut ids = IdCounters::default();
    let mut rarities: BTreeMap<Rarity, u32> = BTreeMap::new();
    let mut total = 0u32;
    for n in 0..10_000 {
        let shape = &shapes[n % shapes.len()];
        let faction = if n % 2 == 0 {
            Faction::Horde
        } else {
            Faction::Alliance
        };
        let made = generate(&db, &mut rng, &mut ids, faction, shape);
        assert_eq!(made.len() + shape.len(), 5);
        let roles: Vec<Role> = shape
            .iter()
            .copied()
            .chain(&made)
            .map(|h| role(&db, h))
            .collect();
        // A party with room for both always has a tank and a healer.
        assert!(roles.contains(&Role::Tank), "[GUILD-011] {roles:?}");
        if made.len() >= 2 || shape.iter().any(|h| role(&db, h) == Role::Tank) {
            assert!(roles.contains(&Role::Healer), "[GUILD-011] {roles:?}");
        }
        // The first generated heroes fill the missing roles, in order.
        let mut need = Vec::new();
        if !shape.iter().any(|h| role(&db, h) == Role::Tank) {
            need.push(Role::Tank);
        }
        if !shape.iter().any(|h| role(&db, h) == Role::Healer) {
            need.push(Role::Healer);
        }
        // Then every further random is DPS: no second tank or healer.
        for (i, h) in made.iter().enumerate() {
            let want = need.get(i).copied().unwrap_or(Role::Dps);
            assert_eq!(role(&db, h), want, "[GUILD-011] {roles:?}");
        }
        let base = if shape.is_empty() {
            13
        } else {
            let sum: u32 = shape.iter().map(|h| u32::from(h.level)).sum();
            u8::try_from(sum / u32::try_from(shape.len()).unwrap()).unwrap()
        };
        let names: BTreeSet<String> = shape
            .iter()
            .copied()
            .chain(&made)
            .map(|h| h.name.to_lowercase())
            .collect();
        assert_eq!(names.len(), 5, "[GUILD-015]");
        for h in &made {
            check_hero(&db, h, faction, base);
            *rarities.entry(h.rarity).or_default() += 1;
            total += 1;
        }
    }
    let w = &db.tuning().guild.rarity_weights_bp;
    for r in Rarity::ALL {
        let got_bp = u64::from(rarities[&r]) * 10_000 / u64::from(total);
        let want = u64::from(*w.get(r));
        assert!(
            got_bp.abs_diff(want) <= 100,
            "{r:?}: {got_bp} bp vs {want} bp over {total} heroes"
        );
    }
}

// [GUILD-011] Issue #42: randoms never add a second tank or healer. Over
// 1000 seeds and the shapes none, tank, healer, tank + healer and one dps,
// the party holds at most max(1, chosen tanks) tanks and the same for
// healers.
#[test]
fn randoms_never_add_a_second_tank_or_healer() {
    let db = content();
    let tank = chosen("spec:warrior.protection", 14, 1);
    let healer = chosen("spec:priest.holy", 12, 2);
    let dps = chosen("spec:mage.fire", 15, 3);
    let shapes: Vec<Vec<&Hero>> = vec![
        vec![],
        vec![&tank],
        vec![&healer],
        vec![&tank, &healer],
        vec![&dps],
    ];
    let count = |heroes: &[&Hero], r: Role| heroes.iter().filter(|h| role(&db, h) == r).count();
    for seed in 1..=1000 {
        for (n, shape) in shapes.iter().enumerate() {
            let mut rng = Rng::new(seed);
            let mut ids = IdCounters::default();
            let faction = if n % 2 == 0 {
                Faction::Horde
            } else {
                Faction::Alliance
            };
            let made = generate(&db, &mut rng, &mut ids, faction, shape);
            let party: Vec<&Hero> = shape.iter().copied().chain(&made).collect();
            for r in [Role::Tank, Role::Healer] {
                let most = count(shape, r).max(1);
                assert!(
                    count(&party, r) <= most,
                    "[GUILD-011] seed {seed} shape {n}: {:?}",
                    party.iter().map(|h| role(&db, h)).collect::<Vec<_>>()
                );
            }
        }
    }
}

// [GUILD-012] (review of 1.6.1) With a fractional party average (15 and
// 16: 15.5, inside RFC's range), no random lands more than `level_jitter`
// from it: the floor base 15 with a jitter of -1 would give 14, 1.5 away.
#[test]
fn level_stays_within_jitter_of_a_fractional_average() {
    let db = content();
    let j = i32::from(db.tuning().guild.level_jitter);
    let tank = chosen("spec:warrior.protection", 15, 1);
    let healer = chosen("spec:priest.holy", 16, 2);
    let party = [&tank, &healer];
    let (sum, n) = (15 + 16, 2);
    let mut rng = Rng::new(7);
    let mut ids = IdCounters::default();
    let mut seen = BTreeSet::new();
    for _ in 0..500 {
        for h in generate(&db, &mut rng, &mut ids, Faction::Horde, &party) {
            // |level - sum/n| <= j, in integers.
            let d = (i32::from(h.level) * n - sum).abs();
            assert!(d <= j * n, "[GUILD-012] level {} vs average 15.5", h.level);
            seen.insert(h.level);
        }
    }
    assert_eq!(seen, BTreeSet::from([15, 16]));
}

// [GUILD-010] Generation is a function of the seed: the same seed gives
// the same heroes, another seed different ones, and the output for seed 1
// is pinned (spec 07 §8 golden). If this fails, the draw order of §3.4
// changed: update the pin only on purpose.
#[test]
fn same_seed_same_heroes_and_pinned_output() {
    let db = content();
    let tank = chosen("spec:warrior.protection", 14, 1);
    let run = |seed| {
        let mut rng = Rng::new(seed);
        let mut ids = IdCounters::default();
        let mut out = generate(&db, &mut rng, &mut ids, Faction::Horde, &[]);
        out.extend(generate(
            &db,
            &mut rng,
            &mut ids,
            Faction::Alliance,
            &[&tank],
        ));
        out
    };
    assert_eq!(run(1), run(1));
    assert_ne!(run(1), run(2));
    let summary: Vec<String> = run(1)
        .iter()
        .map(|h| {
            format!(
                "{} {} {} {} L{} {:?} {:?} {:?}",
                h.id.0,
                h.name,
                h.race.as_str(),
                h.spec.as_str(),
                h.level,
                h.rarity,
                h.traits.iter().map(|t| t.as_str()).collect::<Vec<_>>(),
                h.appearance,
            )
        })
        .collect();
    let got = summary.join("\n");
    let pinned = include_str!("golden_seed1.txt");
    assert_eq!(got.trim(), pinned.trim(), "\n--- got ---\n{got}\n");
}

// [GUILD-015] [GUILD-002] With every name of the race's lists taken,
// generation still succeeds by appending a suffix letter to a name from the
// list, and the result is a valid name (ADR-0022 item 3).
#[test]
fn names_never_run_out() {
    let db = content();
    let mut taken = BTreeSet::new();
    for (_, n) in db.table::<kind::Names>().iter() {
        for list in &n.by_gender {
            taken.extend(list.iter().map(|s| s.to_lowercase()));
        }
    }
    let mut rng = Rng::new(3);
    let mut ids = IdCounters::default();
    let gx = GenContext {
        faction: Faction::Alliance,
        chosen: &[],
        fallback_level: 13,
        level_range: db.get(rfc(&db)).level_range,
        taken_names: taken.clone(),
        origin: Origin::Random { run: RunId(1) },
        tick: Tick::ZERO,
        forced_specs: &[],
    };
    let made = generate_heroes(&db, &mut rng, &mut ids, gx, 5);
    let mut seen = BTreeSet::new();
    for h in &made {
        let lower = h.name.to_lowercase();
        assert!(!taken.contains(&lower), "{}", h.name);
        assert!(seen.insert(lower), "duplicate {}", h.name);
        assert!(
            idle_content::guild::is_valid_name(&h.name, &db.tuning().guild.name_rules),
            "{}",
            h.name
        );
        assert!(suffix_on_a_list_name(&h.name, &taken, &db), "{}", h.name);
    }
}

/// `name` is a taken list name with a one-letter suffix (appended, or
/// replacing the last letter at `name_rules.max`).
fn suffix_on_a_list_name(name: &str, taken: &BTreeSet<String>, db: &ContentDb) -> bool {
    let max = usize::from(db.tuning().guild.name_rules.max);
    let last = name.chars().last().unwrap().to_string();
    let lower = name.to_lowercase();
    taken
        .iter()
        .any(|t| crate::guild::generate::suffixed(t, &last, max) == lower)
}

// [GUILD-002] [GUILD-015] Generation reads `name_rules.max`: with every list
// name at max length and taken, each generated name is a list name whose
// last letter the suffix replaced, still at max length (ADR-0022 item 3).
#[test]
fn generated_suffix_stays_within_max() {
    let db = crate::tests::edited_packs(&["../../content/base"], |path, v| {
        if !path.starts_with("names/") {
            return;
        }
        for item in v["items"].as_array_mut().unwrap() {
            for list in item["by_gender"].as_array_mut().unwrap() {
                for n in list.as_array_mut().unwrap() {
                    let mut s = n.as_str().unwrap().to_owned();
                    while s.chars().count() < 12 {
                        s.push('x');
                    }
                    *n = s.into();
                }
            }
        }
    });
    let max = usize::from(db.tuning().guild.name_rules.max);
    assert_eq!(max, 12, "base content's name_rules.max");
    let mut taken = BTreeSet::new();
    for (_, n) in db.table::<kind::Names>().iter() {
        for list in &n.by_gender {
            taken.extend(list.iter().map(|s| s.to_lowercase()));
        }
    }
    let mut ids = IdCounters::default();
    let gx = GenContext {
        faction: Faction::Horde,
        chosen: &[],
        fallback_level: 13,
        level_range: db.get(rfc(&db)).level_range,
        taken_names: taken.clone(),
        origin: Origin::Random { run: RunId(1) },
        tick: Tick::ZERO,
        forced_specs: &[],
    };
    let made = generate_heroes(&db, &mut Rng::new(5), &mut ids, gx, 5);
    assert_eq!(made.len(), 5);
    for h in &made {
        assert_eq!(h.name.chars().count(), max, "{}", h.name);
        assert!(!taken.contains(&h.name.to_lowercase()), "{}", h.name);
        assert!(
            idle_content::guild::is_valid_name(&h.name, &db.tuning().guild.name_rules),
            "{}",
            h.name
        );
        assert!(suffix_on_a_list_name(&h.name, &taken, &db), "{}", h.name);
    }
}

// [GUILD-002] [GUILD-015] At `name_rules.max` the suffix replaces the last
// letter instead of growing the name (ADR-0022 item 3).
#[test]
fn suffix_replaces_last_letter_at_max() {
    use crate::guild::generate::suffixed;
    assert_eq!(suffixed("Thaliandrass", "b", 12), "Thaliandrasb");
    assert_eq!(suffixed("Thaliandrass", "bc", 12), "Thaliandrabc");
    assert_eq!(suffixed("Thrall", "b", 12), "Thrallb");
    assert_eq!(suffixed("Abcdefghijk", "b", 12), "Abcdefghijkb");
    assert_eq!(suffixed("Élisééééééééé", "b", 12).chars().count(), 12);
    let db = content();
    let rules = &db.tuning().guild.name_rules;
    let max = usize::from(rules.max);
    let long: String = "Thaliandrassxyz".chars().take(max).collect();
    assert!(idle_content::guild::is_valid_name(
        &suffixed(&long, "b", max),
        rules
    ));
}

// [GUILD-014] The rarity multiplier is a permanent aura on the unit: an
// Epic hero's unit has more health than a Common one, through the aura
// `aura:rarity.epic`, not a stat edit.
#[test]
fn rarity_applies_through_its_aura() {
    use crate::combat::setup::{Member, preview};
    let db = content();
    let spec = db
        .key(&idle_content::id::SpecId::new("spec:warrior.protection").unwrap())
        .unwrap();
    let member = |rarity| Member {
        name: String::new(),
        look: Default::default(),
        spec,
        level: 13,
        rarity,
        items: Vec::new(),
        talents: Vec::new(),
        abilities: Vec::new(),
        traits: Vec::new(),
        run_auras: Vec::new(),
        carried: Vec::new(),
        gambit_overrides: None,
        vitals: None,
    };
    let common = preview(&db, &member(Rarity::Common), Tick::ZERO);
    let epic = preview(&db, &member(Rarity::Epic), Tick::ZERO);
    // Both scale the same raw health, so epic / common is the ratio of
    // their multipliers, up to each one's integer rounding.
    let mults = &db.tuning().guild.rarity_stat_mult_bp;
    let (cm, em) = (i64::from(mults.common), i64::from(mults.epic));
    assert!(em > cm);
    let skew = i64::from(epic.stats.health) * cm - i64::from(common.stats.health) * em;
    assert!(skew.abs() < cm + em, "skew {skew}");
    let aura = |r: Rarity| db.table::<kind::Aura>().key_str(&r.aura_id());
    let epic_aura = aura(Rarity::Epic).unwrap();
    assert!(epic.auras.iter().any(|a| a.def == epic_aura));
    // Common carries its aura only while its multiplier is not 10000.
    let common_aura: Vec<_> = aura(Rarity::Common)
        .filter(|_| cm != 10_000)
        .into_iter()
        .collect();
    assert_eq!(
        common.auras.iter().map(|a| a.def).collect::<Vec<_>>(),
        common_aura
    );
}

/// A Horde guild with a Created level-14 Protection Warrior (id 1).
fn hub() -> Game {
    let mut game = Game::new(content(), 11);
    let mut guild = Guild::new("Test".into(), Faction::Horde, Tick::ZERO);
    let mut hero = chosen("spec:warrior.protection", 14, 1);
    hero.race = idle_content::id::RaceId::new("race:orc").unwrap();
    hero.origin = Origin::Created;
    guild.roster.push(hero.id);
    guild.heroes.insert(hero.id, hero);
    game.state.guild = Some(guild);
    game.state.ids.hero(); // id 1 is taken
    game
}

fn start(game: &mut Game, members: Vec<HeroId>, modifiers: Vec<&str>) -> Result<(), CommandError> {
    game.apply(Command::StartRun {
        dungeon: DungeonId::new(RFC).unwrap(),
        guild_members: members,
        modifiers: modifiers
            .into_iter()
            .map(|m| ModifierId::new(m).unwrap())
            .collect(),
    })
}

// [RUN-001] [RUN-002] [DOM-010] StartRun puts the named hero in slot 0,
// fills four randoms of the guild's faction with a healer among them, and
// announces the party; the randoms are `Random` for the run that started.
#[test]
fn start_run_fills_the_party() {
    let mut game = hub();
    start(&mut game, vec![HeroId(1)], vec![]).unwrap();
    let db = content();
    let run = game.state.run.clone().unwrap();
    assert_eq!(run.party.len(), 5);
    assert!(run.party[0].is_guild && run.party[0].hero.id == HeroId(1));
    for m in &run.party[1..] {
        assert!(!m.is_guild);
        assert_eq!(m.hero.origin, Origin::Random { run: run.id });
        assert_eq!(m.hero.faction, Faction::Horde);
        assert!(m.hero.level.abs_diff(14) <= 1);
    }
    assert_eq!(role(&db, &run.party[1].hero), Role::Healer);
    let events = game.drain_events();
    let party = events
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::RunStarted { party, .. } => Some(party.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(party[0].hero, Some(HeroId(1)));
    assert!(party[1..].iter().all(|p| p.hero.is_none()));
    assert_eq!(party[2].name, run.party[2].hero.name);
}

// [RUN-001] [SIM-003] Each rejection leaves the state unchanged.
#[test]
fn start_run_rejections() {
    let mut game = hub();
    let before = game.state.clone();
    let cases: Vec<(Vec<HeroId>, Vec<&str>, CommandError)> = vec![
        (
            vec![HeroId(7)],
            vec![],
            CommandError::NotInRoster(HeroId(7)),
        ),
        (
            vec![HeroId(1), HeroId(1)],
            vec![],
            CommandError::DuplicateMember(HeroId(1)),
        ),
        (vec![HeroId(1); 6], vec![], CommandError::TooManyMembers(6)),
        (
            vec![HeroId(1)],
            vec!["modifier:bolstering", "modifier:bolstering"],
            CommandError::TooManyModifiers(2),
        ),
        (
            vec![HeroId(1)],
            vec!["modifier:nope"],
            CommandError::UnknownContent("modifier:nope".into()),
        ),
    ];
    for (members, mods, err) in cases {
        assert_eq!(start(&mut game, members, mods), Err(err));
        assert_eq!(game.state, before);
    }
    let r = game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:nope").unwrap(),
        guild_members: vec![],
        modifiers: vec![],
    });
    assert_eq!(r, Err(CommandError::UnknownContent("dungeon:nope".into())));
    assert_eq!(game.state, before);
    assert!(game.drain_events().is_empty());
}

// [PROG-060] A dungeon is locked for another faction, below its guild
// level, or until every `unlock_requires` dungeon is in `Progress.cleared`
// (task 1.5.7; the capped `Guild.history` is not read).
#[test]
fn dungeon_unlock_rules() {
    let db = content();
    let mut def = db.get(rfc(&db)).clone();
    let mut guild = Guild::new("T".into(), Faction::Horde, Tick::ZERO);
    let mut progress = crate::state::Progress::default();
    assert!(crate::run::unlocked(&def, &guild, &progress));
    def.factions = vec![Faction::Alliance];
    assert!(!crate::run::unlocked(&def, &guild, &progress));
    def.factions = vec![Faction::Horde];
    def.unlock_min_guild_level = 2;
    assert!(!crate::run::unlocked(&def, &guild, &progress));
    guild.level = 2;
    assert!(crate::run::unlocked(&def, &guild, &progress));
    let wc = DungeonId::new("dungeon:wailing_caverns").unwrap();
    def.unlock_requires = vec![wc.clone()];
    assert!(!crate::run::unlocked(&def, &guild, &progress));
    progress.cleared.insert(
        wc,
        crate::state::ClearRecord {
            count: 1,
            best_ticks: 100,
            first_tick: Tick(100),
        },
    );
    assert!(crate::run::unlocked(&def, &guild, &progress));
}

// [PROG-061] spec 08 §3.9: StartRun refuses a `dungeon_clear` modifier
// until a first clear unlocked it, with nothing changed (`[SIM-003]`);
// an `unlock: none` one is always open. The snapshot lists what it
// accepts.
#[test]
fn start_run_needs_the_modifier_unlocked() {
    let mut game = hub();
    let open = |g: &Game| g.snapshot().progress.modifiers;
    assert!(open(&game).contains(&"modifier:fortified".to_owned()));
    assert!(!open(&game).contains(&"modifier:bolstering".to_owned()));
    let before = game.state.clone();
    assert_eq!(
        start(&mut game, vec![HeroId(1)], vec!["modifier:bolstering"]),
        Err(CommandError::ModifierLocked("modifier:bolstering".into()))
    );
    assert_eq!(game.state, before);
    assert!(game.drain_events().is_empty());
    game.state
        .progress
        .unlocked_modifiers
        .insert(ModifierId::new("modifier:bolstering").unwrap());
    assert!(open(&game).contains(&"modifier:bolstering".to_owned()));
    assert_eq!(
        start(&mut game, vec![HeroId(1)], vec!["modifier:bolstering"]),
        Ok(())
    );
    let mut game = hub();
    assert_eq!(
        start(&mut game, vec![HeroId(1)], vec!["modifier:fortified"]),
        Ok(())
    );
}

// [PROG-060] spec 08 §3.9: `run::locks` names every reason, in order, and is
// empty exactly when `unlocked` says yes; the picker shows them (task 4.5.3).
#[test]
fn dungeon_locks_name_every_reason() {
    let db = content();
    let mut def = db.get(rfc(&db)).clone();
    let guild = Guild::new("T".into(), Faction::Horde, Tick::ZERO);
    let progress = crate::state::Progress::default();
    let wc = DungeonId::new("dungeon:wailing_caverns").unwrap();
    def.factions = vec![Faction::Alliance];
    def.unlock_min_guild_level = 3;
    def.unlock_requires = vec![wc.clone()];
    let locks: Vec<_> = crate::run::locks(&def, &guild, &progress).collect();
    assert_eq!(
        locks,
        vec![
            crate::run::Lock::Faction,
            crate::run::Lock::GuildLevel(3),
            crate::run::Lock::Clear(&wc),
        ]
    );
    assert!(!crate::run::unlocked(&def, &guild, &progress));
}

// [PROG-060] [PROG-061] [SIM-054] The snapshot lists every dungeon and every
// modifier, shut ones too, and its locks agree with what `StartRun` takes:
// a dungeon with no locks starts, one with locks is `DungeonLocked`, and an
// `unlocked: false` modifier is `ModifierLocked` (spec 10 §3.7, task 4.5.3).
#[test]
fn snapshot_shows_what_start_run_refuses() {
    use crate::snapshot::DungeonLock;
    let check = |game: &Game| {
        let progress = game.snapshot().progress;
        assert_eq!(
            progress.dungeons.len(),
            game.content()
                .table::<idle_content::id::kind::Dungeon>()
                .len()
        );
        assert_eq!(
            progress.modifier_list.len(),
            game.content()
                .table::<idle_content::id::kind::Modifier>()
                .len()
        );
        for d in &progress.dungeons {
            let mut trial = copy(game);
            let got = trial.apply(Command::StartRun {
                dungeon: DungeonId::new(&d.dungeon).unwrap(),
                guild_members: vec![HeroId(1)],
                modifiers: vec![],
            });
            if d.unlocked() {
                assert_eq!(got, Ok(()), "{}", d.dungeon);
            } else {
                assert_eq!(got, Err(CommandError::DungeonLocked(d.dungeon.clone())));
            }
        }
        for m in &progress.modifier_list {
            let mut trial = copy(game);
            let got = start(&mut trial, vec![HeroId(1)], vec![m.modifier.as_str()]);
            if m.unlocked {
                assert_eq!(got, Ok(()), "{}", m.modifier);
                assert!(progress.modifiers.contains(&m.modifier));
            } else {
                assert_eq!(got, Err(CommandError::ModifierLocked(m.modifier.clone())));
                assert!(
                    !m.unlocked_by.is_empty(),
                    "{} says how to open it",
                    m.modifier
                );
            }
        }
        progress
    };
    let mut game = hub();
    let fresh = check(&game);
    let wc = fresh
        .dungeons
        .iter()
        .find(|d| d.dungeon == "dungeon:wailing_caverns")
        .unwrap();
    assert_eq!(
        wc.locks,
        vec![DungeonLock::Clear {
            dungeon: RFC.to_owned(),
            name: "Ragefire Chasm".to_owned(),
        }]
    );
    let venomous = fresh
        .modifier_list
        .iter()
        .find(|m| m.modifier == "modifier:venomous")
        .unwrap();
    assert!(!venomous.unlocked);
    assert_eq!(venomous.unlocked_by, vec!["Wailing Caverns".to_owned()]);
    let fortified = fresh
        .modifier_list
        .iter()
        .find(|m| m.modifier == "modifier:fortified")
        .unwrap();
    assert!(fortified.unlocked && fortified.unlocked_by.is_empty());
    assert!(
        !fortified.enemy_lines.is_empty(),
        "Fortified says what it does"
    );

    // After a clear of RFC, WC opens and RFC's modifiers unlock.
    let rfc_id = DungeonId::new(RFC).unwrap();
    game.state.progress.cleared.insert(
        rfc_id.clone(),
        crate::state::ClearRecord {
            count: 1,
            best_ticks: 100,
            first_tick: Tick(100),
        },
    );
    let rfc_def = db_dungeon(&rfc_id);
    for m in rfc_def.unlocks_modifiers {
        game.state.progress.unlocked_modifiers.insert(m);
    }
    let after = check(&game);
    assert!(
        after
            .dungeons
            .iter()
            .find(|d| d.dungeon == "dungeon:wailing_caverns")
            .unwrap()
            .unlocked()
    );
}

fn db_dungeon(id: &DungeonId) -> idle_content::run::DungeonDef {
    let db = content();
    db.get(db.key(id).unwrap()).clone()
}

/// A second game in the same state, to try a command on.
fn copy(game: &Game) -> Game {
    let mut trial = Game::new(content(), 11);
    trial.state = game.state.clone();
    trial
}

// [GUILD-016] A guild member's progression on the run goes back to its
// roster hero at run end; the randoms are not added to the guild.
#[test]
fn run_end_writes_back_guild_members() {
    let mut game = hub();
    start(&mut game, vec![HeroId(1)], vec![]).unwrap();
    {
        let run = game.state.run.as_mut().unwrap();
        run.party[0].hero.level = 15;
        run.party[0].hero.xp = 123;
        run.party[0].hero.pending_talent_tiers = vec![15];
    }
    game.apply(Command::AbandonRun).unwrap();
    game.apply(Command::AcknowledgeSummary).unwrap();
    let guild = game.state.guild.as_ref().unwrap();
    let h = &guild.heroes[&HeroId(1)];
    assert_eq!(
        (h.level, h.xp, h.pending_talent_tiers.clone()),
        (15, 123, vec![15])
    );
    assert_eq!(guild.roster, vec![HeroId(1)]);
    assert_eq!(guild.heroes.len(), 1);
}
