//! Spec 08 §3.2–§3.3 tests (task 1.7.1): `PickTalent`, talents realized
//! in combat (aura or kit ability), the run-end `TalentPick` choices, and
//! stats following a level-up.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use idle_content::ContentDb;
use idle_content::common::ChoiceKind;
use idle_content::id::{AuraId, ClassId, DungeonId, RaceId, SpecId, TalentId};

use crate::combat::setup::{self, Member};
use crate::state::{Appearance, ChoiceContext, HeroId, Phase, RunOutcome, TalentPick, Tick};
use crate::tests::content;
use crate::{Command, CommandError, EventKind, Game};

fn talent(id: &str) -> TalentId {
    TalentId::new(id).unwrap()
}

/// Grom, an orc protection warrior created at level 13 with tier 10
/// pending, his starter trait picked.
fn founded() -> Game {
    let mut game = Game::new(content(), 11);
    game.apply(Command::CreateHero {
        name: "grom".into(),
        race: RaceId::new("race:orc").unwrap(),
        class: ClassId::new("class:warrior").unwrap(),
        spec: SpecId::new("spec:warrior.protection").unwrap(),
        appearance: Appearance::default(),
    })
    .unwrap();
    let choice = game.pending_choice().unwrap().id;
    game.apply(Command::ResolveChoice {
        choice,
        option: 0,
        payload: None,
    })
    .unwrap();
    game.drain_events();
    game
}

fn grom(game: &Game) -> &crate::state::Hero {
    let g = game.state.guild.as_ref().unwrap();
    &g.heroes[&g.roster[0]]
}

/// Starts RFC with Grom and four randoms and settles it with `outcome`.
fn finish(game: &mut Game, outcome: RunOutcome) {
    let me = game.state.guild.as_ref().unwrap().roster[0];
    game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        guild_members: vec![me],
        modifiers: vec![],
    })
    .unwrap();
    let run = game.state.run.as_mut().unwrap();
    run.cleared = outcome == RunOutcome::Cleared;
    crate::run::finish::settle(&mut game.ctx(), outcome);
}

// Done (1.7.1) [PROG-010] [SIM-003] `PickTalent` is rejected, with nothing
// changed, for a hero not in the roster, an unknown talent, another spec's
// talent, and a tier that is not pending; a valid pick spends the tier,
// records `TalentPick { tier, talent }` and emits `TalentPicked`.
#[test]
fn pick_talent_checks_roster_spec_and_pending_tier() {
    let mut game = founded();
    let me = game.state.guild.as_ref().unwrap().roster[0];
    assert_eq!(grom(&game).pending_talent_tiers, vec![10]);
    let rejected = [
        (
            HeroId(99),
            "talent:warrior.protection.toughness",
            CommandError::NotInRoster(HeroId(99)),
        ),
        (
            me,
            "talent:warrior.protection.nothing",
            CommandError::UnknownContent("talent:warrior.protection.nothing".into()),
        ),
        (
            me,
            "talent:mage.fire.ignite",
            CommandError::TalentNotOfSpec {
                talent: "talent:mage.fire.ignite".into(),
                spec: "spec:warrior.protection".into(),
            },
        ),
        (
            me,
            "talent:warrior.protection.defiance",
            CommandError::TalentTierNotPending { hero: me, tier: 15 },
        ),
    ];
    for (hero, id, want) in rejected {
        let before = game.state_hash();
        let got = game.apply(Command::PickTalent {
            hero,
            talent: talent(id),
        });
        assert_eq!(got, Err(want), "{id}");
        assert_eq!(game.state_hash(), before);
        assert!(game.drain_events().is_empty());
    }

    game.apply(Command::PickTalent {
        hero: me,
        talent: talent("talent:warrior.protection.anticipation"),
    })
    .unwrap();
    assert!(grom(&game).pending_talent_tiers.is_empty());
    assert_eq!(
        grom(&game).talents,
        vec![TalentPick {
            tier: 10,
            talent: talent("talent:warrior.protection.anticipation"),
        }]
    );
    let events = game.drain_events();
    assert!(matches!(
        &events[..],
        [e] if e.kind == EventKind::TalentPicked {
            hero: me,
            talent: "talent:warrior.protection.anticipation".into(),
            tier: 10,
        }
    ));
    // The tier is spent: its other talent is now refused.
    assert_eq!(
        game.apply(Command::PickTalent {
            hero: me,
            talent: talent("talent:warrior.protection.toughness"),
        }),
        Err(CommandError::TalentTierNotPending { hero: me, tier: 10 })
    );
    let snap = game.snapshot();
    let view = &snap.roster[0];
    assert_eq!(view.talents.len(), 1);
    assert!(view.pending_talent_tiers.is_empty());
}

fn member(db: &ContentDb, spec: &str, level: u8, talents: &[&str]) -> Member {
    Member {
        name: String::new(),
        look: Default::default(),
        spec: db.key(&SpecId::new(spec).unwrap()).unwrap(),
        level,
        rarity: idle_content::common::Rarity::Common,
        items: Vec::new(),
        talents: talents
            .iter()
            .map(|t| db.key(&talent(t)).unwrap())
            .collect(),
        abilities: crate::combat::setup::full_pool(
            db,
            db.key(&SpecId::new(spec).unwrap()).unwrap(),
        ),
        traits: Vec::new(),
        run_auras: Vec::new(),
        carried: Vec::new(),
        gambit_overrides: None,
        vitals: None,
    }
}

// Done (1.7.1) [PROG-011] An aura talent is a `Permanent` aura on the
// hero's unit, and its modifier reaches the composed stats (Toughness:
// armor +10%).
#[test]
fn aura_talent_is_a_permanent_aura_in_combat() {
    let db = content();
    let aura = db
        .key(&AuraId::new("aura:talent.warrior.toughness").unwrap())
        .unwrap();
    let plain = setup::preview(
        &db,
        &member(&db, "spec:warrior.protection", 13, &[]),
        Tick::ZERO,
    );
    let tough = setup::preview(
        &db,
        &member(
            &db,
            "spec:warrior.protection",
            13,
            &["talent:warrior.protection.toughness"],
        ),
        Tick::ZERO,
    );
    assert!(!plain.auras.iter().any(|a| a.def == aura));
    assert!(tough.auras.iter().any(|a| a.def == aura));
    assert_eq!(
        tough.stats.armor,
        plain.stats.armor + plain.stats.armor / 10,
        "armor +10%"
    );
}

fn layered() -> Arc<ContentDb> {
    static DB: OnceLock<Arc<ContentDb>> = OnceLock::new();
    DB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let dirs = [
            root.join("../../content/base"),
            root.join("tests/packs/combat"),
            root.join("tests/packs/talents"),
        ];
        let dirs: Vec<&Path> = dirs.iter().map(|d| d.as_path()).collect();
        Arc::new(idle_content::load_dirs(&dirs).expect("base + combat + talents loads"))
    })
    .clone()
}

// Done (1.7.1) [PROG-011] An ability talent is a kit addition: a rule that
// uses the ability stays on the unit only once the talent is picked.
#[test]
fn ability_talent_is_usable_only_once_picked() {
    let db = layered();
    let bolt = db
        .key(&idle_content::id::AbilityId::new("ability:test.slow_bolt").unwrap())
        .unwrap();
    let rule: idle_content::combat::Gambit = serde_json::from_value(serde_json::json!({
        "priority": 0,
        "condition": "always",
        "ability": "ability:test.slow_bolt",
        "target": "highest_threat_enemy"
    }))
    .expect("gambit");
    let with = |talents: &[&str]| {
        let mut m = member(&db, "spec:mage.fire", 13, talents);
        m.gambit_overrides = Some(vec![rule.clone()]);
        setup::preview(&db, &m, Tick::ZERO)
    };
    let has_bolt =
        |u: &crate::combat::unit::Unit| u.gambits.iter().any(|g| g.ability == Some(bolt));
    assert!(!has_bolt(&with(&[])));
    assert!(!has_bolt(&with(&["talent:mage.fire.ignite"])));
    assert!(has_bolt(&with(&["talent:mage.fire.slow_bolt"])));
}

// Done (1.7.1) [PROG-004] A level-up recomputes stats: the next fight
// builds the member from `ClassDef.base_stats` at the new level.
#[test]
fn level_up_recomputes_stats() {
    let mut game = founded();
    let me = game.state.guild.as_ref().unwrap().roster[0];
    game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        guild_members: vec![me],
        modifiers: vec![],
    })
    .unwrap();
    let db = content();
    let unit = |game: &Game| {
        let run = game.state.run.as_ref().unwrap();
        let m = &crate::run::encounter::members(&db, run, Tick::ZERO)[0];
        setup::preview(&db, m, Tick::ZERO)
    };
    let before = unit(&game);
    assert_eq!(before.level, 13);
    let t = &db.tuning().progression;
    let need = u64::from(t.xp_to_next[12]);
    let mut events = crate::events::EventBuffer::default();
    let run = game.state.run.as_mut().unwrap();
    let mut rng = crate::rng::Rng::new(1);
    super::award(
        &mut events,
        Tick::ZERO,
        &db,
        &mut rng,
        0,
        &mut run.party[0],
        need,
    );
    let after = unit(&game);
    assert_eq!(after.level, 14);
    let class = db.by_id(&ClassId::new("class:warrior").unwrap()).unwrap();
    assert_eq!(after.base, crate::stats::class_base(class, 14));
    assert_ne!(after.base, before.base);
    assert!(after.stats.health > before.stats.health);
}

// Done (1.7.1) [PROG-012] With auto-pick on, a run's summary asks one
// `TalentPick` per pending tier of each guild member (the spec's default
// talent first), before the invite; the policy takes the first option, the
// tier is spent, and the invite follows. With auto-pick off nothing is
// asked and the tier waits for the hub.
#[test]
fn run_end_talent_picks_come_before_the_invite() {
    let mut game = founded();
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    finish(&mut game, RunOutcome::Cleared);
    let choice = game.pending_choice().unwrap().clone();
    assert_eq!(choice.kind, ChoiceKind::TalentPick);
    assert_eq!(game.state.phase(), Phase::FinishedChoice);
    // Toughness is the protection default for tier 10.
    assert_eq!(choice.options.len(), 2);
    assert_eq!(choice.options[0].label, "Toughness");
    game.drain_events();
    game.tick();
    let events = game.drain_events();
    assert!(events.iter().any(|e| matches!(
        &e.kind,
        EventKind::TalentPicked { tier: 10, talent, .. }
            if talent == "talent:warrior.protection.toughness"
    )));
    assert!(grom(&game).pending_talent_tiers.is_empty());
    assert_eq!(
        game.pending_choice().map(|c| c.kind),
        Some(ChoiceKind::Invite)
    );

    // Auto-pick off: straight to the invite, the tier still pending.
    let mut game = founded();
    finish(&mut game, RunOutcome::Cleared);
    assert_eq!(
        game.pending_choice().map(|c| c.kind),
        Some(ChoiceKind::Invite)
    );
    assert_eq!(grom(&game).pending_talent_tiers, vec![10]);

    // A wipe asks the talents too, and then nothing (no invite).
    let mut game = founded();
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    finish(
        &mut game,
        RunOutcome::Wiped {
            at: crate::state::WipeSite::Random {
                pack: idle_content::id::PackId::new("pack:rfc.trogg_duo").unwrap(),
            },
        },
    );
    assert_eq!(
        game.pending_choice().map(|c| c.kind),
        Some(ChoiceKind::TalentPick)
    );
    game.tick();
    assert!(game.pending_choice().is_none());
    assert_eq!(game.state.phase(), Phase::Finished);
}

// Done (1.7.1) [PROG-012] [SIM-042] Offline with auto-pick on, a hero
// with several pending tiers never stalls the summary: each tier is asked
// and answered in turn, every tier is spent, and the run can be
// acknowledged. 1.8.2: offline forces auto-pick on, so the same holds
// with the player's auto-pick off.
#[test]
fn pending_talents_never_stall_offline() {
    for auto_pick in [true, false] {
        pending_talents_never_stall_offline_with(auto_pick);
    }
}

fn pending_talents_never_stall_offline_with(auto_pick: bool) {
    let mut game = founded();
    game.state.offline = true;
    game.apply(Command::SetAutoPick { enabled: auto_pick })
        .unwrap();
    {
        let g = game.state.guild.as_mut().unwrap();
        let me = g.roster[0];
        let h = g.heroes.get_mut(&me).unwrap();
        h.level = 25;
        h.pending_talent_tiers = vec![10, 15, 20, 25];
    }
    finish(&mut game, RunOutcome::Cleared);
    let mut asked = 0;
    for _ in 0..20 {
        let Some(c) = game.pending_choice() else {
            break;
        };
        if c.kind == ChoiceKind::TalentPick {
            asked += 1;
        }
        game.tick();
    }
    assert_eq!(asked, 4);
    assert!(game.pending_choice().is_none(), "never stalls");
    let h = grom(&game);
    assert!(h.pending_talent_tiers.is_empty());
    let tiers: Vec<u8> = h.talents.iter().map(|t| t.tier).collect();
    assert_eq!(tiers, vec![10, 15, 20, 25]);
    game.apply(Command::AcknowledgeSummary).unwrap();
    assert_eq!(game.state.phase(), Phase::Hub);
}

// Review of 1.7.1 [PROG-012] A roster hero left out of the run (benched)
// with a pending tier is asked at run end too, after the party's guild
// members, so its tier is not left unspent indefinitely.
#[test]
fn benched_hero_pending_tier_is_asked_at_run_end() {
    let mut game = founded();
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let bench = {
        let g = game.state.guild.as_mut().unwrap();
        let me = g.roster[0];
        let mut h = g.heroes[&me].clone();
        h.id = HeroId(me.0 + 100);
        g.roster.push(h.id);
        g.heroes.insert(h.id, h);
        HeroId(me.0 + 100)
    };
    finish(&mut game, RunOutcome::Cleared);
    let mut asked = 0;
    while game
        .pending_choice()
        .is_some_and(|c| c.kind == ChoiceKind::TalentPick)
    {
        asked += 1;
        game.tick();
    }
    assert_eq!(asked, 2, "the party member, then the benched hero");
    let g = game.state.guild.as_ref().unwrap();
    assert!(g.heroes[&bench].pending_talent_tiers.is_empty());
    assert_eq!(g.heroes[&bench].talents.len(), 1);
    assert_eq!(
        game.pending_choice().map(|c| c.kind),
        Some(ChoiceKind::Invite)
    );
}

// Review of 1.7.1 [PROG-012] spec 07 §3.4: a random that reaches a talent
// tier during the run gets its spec's default talent for that tier at
// once (randoms are not weaker than guild heroes of their level), so it
// carries no pending tier into the fight or into the roster if recruited.
#[test]
fn random_reaching_a_tier_mid_run_gets_its_default_talent() {
    let mut game = founded();
    let me = game.state.guild.as_ref().unwrap().roster[0];
    game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        guild_members: vec![me],
        modifiers: vec![],
    })
    .unwrap();
    let db = content();
    let t = &db.tuning().progression;
    let run = game.state.run.as_mut().unwrap();
    let random = &mut run.party[1];
    assert!(random.guild_hero().is_none());
    random.hero.level = 9;
    random.hero.xp = u64::from(t.xp_to_next[8]) - 1;
    random.hero.talents.retain(|p| p.tier < 10);
    random.hero.pending_talent_tiers.clear();
    let spec = random.hero.spec.clone();
    crate::run::finish::clear(&mut game.ctx());
    let random = &game.state.run.as_ref().unwrap().party[1].hero;
    assert!(random.level >= 10);
    assert!(random.pending_talent_tiers.is_empty());
    let want = db
        .by_id(&spec)
        .unwrap()
        .default_talents
        .iter()
        .find(|t| db.by_id(*t).is_some_and(|d| d.tier == 10))
        .cloned()
        .unwrap();
    assert!(
        random.talents.contains(&TalentPick {
            tier: 10,
            talent: want
        }),
        "{:?}",
        random.talents
    );
    // The guild member keeps its tier pending for the run-end pick.
    let grom = &game.state.run.as_ref().unwrap().party[0].hero;
    assert_eq!(grom.pending_talent_tiers, vec![10]);
}

// I31.7 [PROG-001] [PROG-010] spec 08 §3.2–§3.3 (issue #31 D2): the cap-30
// tier unlocks at level 30 and not before, and its talent can be picked;
// every spec has two tier-30 talents and a default among them, so a random
// at 30 gets one too.
#[test]
fn talent_tier_30_unlocks_at_30() {
    use idle_content::id::kind;
    let db = content();
    let t = &db.tuning().progression;
    assert!(t.talent_tiers.contains(&30) && t.level_cap >= 30);

    let mut game = founded();
    let me = game.state.guild.as_ref().unwrap().roster[0];
    {
        let g = game.state.guild.as_mut().unwrap();
        let h = g.heroes.get_mut(&me).unwrap();
        h.level = 29;
        h.xp = 0;
        h.pending_talent_tiers.clear();
        let need = u64::from(t.xp_to_next[28]);
        let short = super::gain(t, h, need - 1);
        assert!(short.tiers.is_empty() && h.level == 29, "{short:?}");
        let reached = super::gain(t, h, 1);
        assert_eq!(reached.levels, vec![30]);
        assert_eq!(reached.tiers, vec![30]);
        assert_eq!(h.pending_talent_tiers, vec![30]);
    }
    game.apply(Command::PickTalent {
        hero: me,
        talent: talent("talent:warrior.protection.last_stand"),
    })
    .unwrap();
    assert!(grom(&game).talents.contains(&TalentPick {
        tier: 30,
        talent: talent("talent:warrior.protection.last_stand"),
    }));

    for (_, spec) in db.table::<kind::Spec>().iter() {
        let tier30: Vec<&TalentId> = db
            .table::<kind::Talent>()
            .iter()
            .filter(|(_, d)| d.spec == spec.id && d.tier == 30)
            .map(|(_, d)| &d.id)
            .collect();
        assert_eq!(tier30.len(), 2, "{}", spec.id);
        assert!(
            spec.default_talents.iter().any(|d| tier30.contains(&d)),
            "{} has no tier-30 default",
            spec.id
        );
    }
}

// I40.3 [PROG-001] [PROG-010] spec 08 §3.2–§3.3 (issue #40 D1): the cap-35
// tier unlocks at level 35 and not before, and its talent can be picked;
// every spec has two tier-35 talents and exactly one default among them
// (listed first among the tier's options), so a random at 35 gets one too.
#[test]
fn talent_tier_35_unlocks_at_35() {
    use idle_content::id::kind;
    let db = content();
    let t = &db.tuning().progression;
    assert!(t.talent_tiers.contains(&35) && t.level_cap >= 35);

    let mut game = founded();
    let me = game.state.guild.as_ref().unwrap().roster[0];
    {
        let g = game.state.guild.as_mut().unwrap();
        let h = g.heroes.get_mut(&me).unwrap();
        h.level = 34;
        h.xp = 0;
        h.pending_talent_tiers.clear();
        let need = u64::from(t.xp_to_next[33]);
        let short = super::gain(t, h, need - 1);
        assert!(short.tiers.is_empty() && h.level == 34, "{short:?}");
        let reached = super::gain(t, h, 1);
        assert_eq!(reached.levels, vec![35]);
        assert_eq!(reached.tiers, vec![35]);
        assert_eq!(h.pending_talent_tiers, vec![35]);
    }
    game.apply(Command::PickTalent {
        hero: me,
        talent: talent("talent:warrior.protection.shield_slam"),
    })
    .unwrap();
    assert!(grom(&game).talents.contains(&TalentPick {
        tier: 35,
        talent: talent("talent:warrior.protection.shield_slam"),
    }));

    for (_, spec) in db.table::<kind::Spec>().iter() {
        let tier35: Vec<&TalentId> = db
            .table::<kind::Talent>()
            .iter()
            .filter(|(_, d)| d.spec == spec.id && d.tier == 35)
            .map(|(_, d)| &d.id)
            .collect();
        assert_eq!(tier35.len(), 2, "{}", spec.id);
        let defaults: Vec<_> = spec
            .default_talents
            .iter()
            .filter(|d| tier35.contains(d))
            .collect();
        assert_eq!(defaults.len(), 1, "{} needs one tier-35 default", spec.id);
    }
}

// I43.4 [PROG-001] [PROG-010] spec 08 §3.2–§3.3 (issue #43 D1): the cap-40
// tier unlocks at level 40 and not before, and its talent can be picked;
// every spec has two tier-40 talents and exactly one default among them,
// so a random at 40 gets one too.
#[test]
fn talent_tier_40_unlocks_at_40() {
    use idle_content::id::kind;
    let db = content();
    let t = &db.tuning().progression;
    assert!(t.talent_tiers.contains(&40) && t.level_cap >= 40);

    let mut game = founded();
    let me = game.state.guild.as_ref().unwrap().roster[0];
    {
        let g = game.state.guild.as_mut().unwrap();
        let h = g.heroes.get_mut(&me).unwrap();
        h.level = 39;
        h.xp = 0;
        h.pending_talent_tiers.clear();
        let need = u64::from(t.xp_to_next[38]);
        let short = super::gain(t, h, need - 1);
        assert!(short.tiers.is_empty() && h.level == 39, "{short:?}");
        let reached = super::gain(t, h, 1);
        assert_eq!(reached.levels, vec![40]);
        assert_eq!(reached.tiers, vec![40]);
        assert_eq!(h.pending_talent_tiers, vec![40]);
    }
    game.apply(Command::PickTalent {
        hero: me,
        talent: talent("talent:warrior.protection.concussion_blow"),
    })
    .unwrap();
    assert!(grom(&game).talents.contains(&TalentPick {
        tier: 40,
        talent: talent("talent:warrior.protection.concussion_blow"),
    }));

    for (_, spec) in db.table::<kind::Spec>().iter() {
        let tier40: Vec<&TalentId> = db
            .table::<kind::Talent>()
            .iter()
            .filter(|(_, d)| d.spec == spec.id && d.tier == 40)
            .map(|(_, d)| &d.id)
            .collect();
        assert_eq!(tier40.len(), 2, "{}", spec.id);
        let defaults: Vec<_> = spec
            .default_talents
            .iter()
            .filter(|d| tier40.contains(d))
            .collect();
        assert_eq!(defaults.len(), 1, "{} needs one tier-40 default", spec.id);
    }
}

// I45.3 [PROG-001] [PROG-010] spec 08 §3.2–§3.3 (issue #45 D1): the cap-45
// tier unlocks at level 45 and not before, and its talent can be picked;
// every spec has two tier-45 talents and exactly one default among them,
// so a random at 45 gets one too.
#[test]
fn talent_tier_45_unlocks_at_45() {
    use idle_content::id::kind;
    let db = content();
    let t = &db.tuning().progression;
    assert!(t.talent_tiers.contains(&45) && t.level_cap >= 45);

    let mut game = founded();
    let me = game.state.guild.as_ref().unwrap().roster[0];
    {
        let g = game.state.guild.as_mut().unwrap();
        let h = g.heroes.get_mut(&me).unwrap();
        h.level = 44;
        h.xp = 0;
        h.pending_talent_tiers.clear();
        let need = u64::from(t.xp_to_next[43]);
        let short = super::gain(t, h, need - 1);
        assert!(short.tiers.is_empty() && h.level == 44, "{short:?}");
        let reached = super::gain(t, h, 1);
        assert_eq!(reached.levels, vec![45]);
        assert_eq!(reached.tiers, vec![45]);
        assert_eq!(h.pending_talent_tiers, vec![45]);
    }
    game.apply(Command::PickTalent {
        hero: me,
        talent: talent("talent:warrior.protection.improved_sunder_armor"),
    })
    .unwrap();
    assert!(grom(&game).talents.contains(&TalentPick {
        tier: 45,
        talent: talent("talent:warrior.protection.improved_sunder_armor"),
    }));

    for (_, spec) in db.table::<kind::Spec>().iter() {
        let tier45: Vec<&TalentId> = db
            .table::<kind::Talent>()
            .iter()
            .filter(|(_, d)| d.spec == spec.id && d.tier == 45)
            .map(|(_, d)| &d.id)
            .collect();
        assert_eq!(tier45.len(), 2, "{}", spec.id);
        let defaults: Vec<_> = spec
            .default_talents
            .iter()
            .filter(|d| tier45.contains(d))
            .collect();
        assert_eq!(defaults.len(), 1, "{} needs one tier-45 default", spec.id);
    }
}

// I47.3 [PROG-001] [PROG-010] spec 08 §3.2–§3.3 (issue #47 D1): the cap-50
// tier unlocks at level 50 and not before, and its talent can be picked;
// every spec has two tier-50 talents and exactly one default among them,
// so a random at 50 gets one too.
#[test]
fn talent_tier_50_unlocks_at_50() {
    use idle_content::id::kind;
    let db = content();
    let t = &db.tuning().progression;
    assert!(t.talent_tiers.contains(&50) && t.level_cap >= 50);

    let mut game = founded();
    let me = game.state.guild.as_ref().unwrap().roster[0];
    {
        let g = game.state.guild.as_mut().unwrap();
        let h = g.heroes.get_mut(&me).unwrap();
        h.level = 49;
        h.xp = 0;
        h.pending_talent_tiers.clear();
        let need = u64::from(t.xp_to_next[48]);
        let short = super::gain(t, h, need - 1);
        assert!(short.tiers.is_empty() && h.level == 49, "{short:?}");
        let reached = super::gain(t, h, 1);
        assert_eq!(reached.levels, vec![50]);
        assert_eq!(reached.tiers, vec![50]);
        assert_eq!(h.pending_talent_tiers, vec![50]);
    }
    game.apply(Command::PickTalent {
        hero: me,
        talent: talent("talent:warrior.protection.improved_demoralizing_shout"),
    })
    .unwrap();
    assert!(grom(&game).talents.contains(&TalentPick {
        tier: 50,
        talent: talent("talent:warrior.protection.improved_demoralizing_shout"),
    }));

    for (_, spec) in db.table::<kind::Spec>().iter() {
        let tier50: Vec<&TalentId> = db
            .table::<kind::Talent>()
            .iter()
            .filter(|(_, d)| d.spec == spec.id && d.tier == 50)
            .map(|(_, d)| &d.id)
            .collect();
        assert_eq!(tier50.len(), 2, "{}", spec.id);
        let defaults: Vec<_> = spec
            .default_talents
            .iter()
            .filter(|d| tier50.contains(d))
            .collect();
        assert_eq!(defaults.len(), 1, "{} needs one tier-50 default", spec.id);
    }
}

// I49.3 [PROG-001] [PROG-010] spec 08 §3.2–§3.3 (issue #49 D1): the cap-55
// tier unlocks at level 55 and not before, and its talent can be picked;
// every spec has two tier-55 talents and exactly one default among them,
// so a random at 55 gets one too.
#[test]
fn talent_tier_55_unlocks_at_55() {
    use idle_content::id::kind;
    let db = content();
    let t = &db.tuning().progression;
    assert!(t.talent_tiers.contains(&55) && t.level_cap >= 55);

    let mut game = founded();
    let me = game.state.guild.as_ref().unwrap().roster[0];
    {
        let g = game.state.guild.as_mut().unwrap();
        let h = g.heroes.get_mut(&me).unwrap();
        h.level = 54;
        h.xp = 0;
        h.pending_talent_tiers.clear();
        let need = u64::from(t.xp_to_next[53]);
        let short = super::gain(t, h, need - 1);
        assert!(short.tiers.is_empty() && h.level == 54, "{short:?}");
        let reached = super::gain(t, h, 1);
        assert_eq!(reached.levels, vec![55]);
        assert_eq!(reached.tiers, vec![55]);
        assert_eq!(h.pending_talent_tiers, vec![55]);
    }
    game.apply(Command::PickTalent {
        hero: me,
        talent: talent("talent:warrior.protection.improved_disarm"),
    })
    .unwrap();
    assert!(grom(&game).talents.contains(&TalentPick {
        tier: 55,
        talent: talent("talent:warrior.protection.improved_disarm"),
    }));

    for (_, spec) in db.table::<kind::Spec>().iter() {
        let tier55: Vec<&TalentId> = db
            .table::<kind::Talent>()
            .iter()
            .filter(|(_, d)| d.spec == spec.id && d.tier == 55)
            .map(|(_, d)| &d.id)
            .collect();
        assert_eq!(tier55.len(), 2, "{}", spec.id);
        let defaults: Vec<_> = spec
            .default_talents
            .iter()
            .filter(|d| tier55.contains(d))
            .collect();
        assert_eq!(defaults.len(), 1, "{} needs one tier-55 default", spec.id);
    }
}

// I53.4 [PROG-001] [PROG-010] spec 08 §3.2–§3.3 (issue #53 D5): the cap-60
// tier unlocks at level 60 and not before, and its talent can be picked;
// every spec has two tier-60 talents and exactly one default among them,
// so a random at 60 gets one too.
#[test]
fn talent_tier_60_unlocks_at_60() {
    use idle_content::id::kind;
    let db = content();
    let t = &db.tuning().progression;
    assert!(t.talent_tiers.contains(&60) && t.level_cap >= 60);

    let mut game = founded();
    let me = game.state.guild.as_ref().unwrap().roster[0];
    {
        let g = game.state.guild.as_mut().unwrap();
        let h = g.heroes.get_mut(&me).unwrap();
        h.level = 59;
        h.xp = 0;
        h.pending_talent_tiers.clear();
        let need = u64::from(t.xp_to_next[58]);
        let short = super::gain(t, h, need - 1);
        assert!(short.tiers.is_empty() && h.level == 59, "{short:?}");
        let reached = super::gain(t, h, 1);
        assert_eq!(reached.levels, vec![60]);
        assert_eq!(reached.tiers, vec![60]);
        assert_eq!(h.pending_talent_tiers, vec![60]);
    }
    game.apply(Command::PickTalent {
        hero: me,
        talent: talent("talent:warrior.protection.improved_bloodrage"),
    })
    .unwrap();
    assert!(grom(&game).talents.contains(&TalentPick {
        tier: 60,
        talent: talent("talent:warrior.protection.improved_bloodrage"),
    }));

    for (_, spec) in db.table::<kind::Spec>().iter() {
        let tier60: Vec<&TalentId> = db
            .table::<kind::Talent>()
            .iter()
            .filter(|(_, d)| d.spec == spec.id && d.tier == 60)
            .map(|(_, d)| &d.id)
            .collect();
        assert_eq!(tier60.len(), 2, "{}", spec.id);
        let defaults: Vec<_> = spec
            .default_talents
            .iter()
            .filter(|d| tier60.contains(d))
            .collect();
        assert_eq!(defaults.len(), 1, "{} needs one tier-60 default", spec.id);
    }
}

// Done (1.7.3, 1.7.5) [PROG-012] [SIM-050] [SIM-054] spec 02 §4.12,
// spec 08 §3.3 `TalentPick { hero, tier }`: a run-end `TalentPick` carries
// its hero and tier as the choice's context, on `ChoiceRequested` and in
// the snapshot's `pending_choice`, so two same-spec heroes' picks are told
// apart from events alone; the invite after them has no context.
#[test]
fn a_talent_pick_choice_carries_its_hero_and_tier() {
    let mut game = founded();
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let (me, bench) = {
        let g = game.state.guild.as_mut().unwrap();
        let me = g.roster[0];
        let mut h = g.heroes[&me].clone();
        h.id = HeroId(me.0 + 100);
        h.name = "Thrall".into();
        h.pending_talent_tiers = vec![15];
        g.roster.push(h.id);
        g.heroes.insert(h.id, h);
        (me, HeroId(me.0 + 100))
    };
    game.drain_events();
    finish(&mut game, RunOutcome::Cleared);

    // The context of the one `ChoiceRequested` since the last call, which
    // the snapshot's pending choice repeats.
    let requested = |game: &mut Game| {
        let asked: Vec<_> = game
            .drain_events()
            .into_iter()
            .filter_map(|e| match e.kind {
                EventKind::ChoiceRequested { choice } => Some(choice),
                _ => None,
            })
            .collect();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(game.snapshot().pending_choice.as_ref(), Some(&asked[0]));
        (asked[0].kind, asked[0].context.clone())
    };
    let talent = |hero, tier| {
        (
            ChoiceKind::TalentPick,
            Some(ChoiceContext::TalentPick { hero, tier }),
        )
    };
    assert_eq!(requested(&mut game), talent(me, 10));
    game.tick();
    assert_eq!(requested(&mut game), talent(bench, 15));
    game.tick();
    assert_eq!(requested(&mut game), (ChoiceKind::Invite, None));
}
