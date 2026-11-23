//! Guild mission tests: spec 07 §3.10 (issue #61, tasks I61.3 and I61.4;
//! issue #62, I62.2). The board, `StartMission` / `RecallMission`, the busy
//! rule, ready missions and `CollectMission`, finishing with XP, gold, items
//! and recruits, and the read-only odds.

use std::sync::Arc;

use idle_content::ContentDb;
use idle_content::common::Faction;
use idle_content::id::{DungeonId, MissionDefId, RaceId};
use idle_content::progression::ArmorType;

use crate::events::{DropReason, MissionOutcome};
use crate::rng::Stream;
use crate::state::{
    ActiveMission, Candidate, Hero, HeroId, ItemInstance, ItemInstanceId, MissionId, Origin, Phase,
    RunId, Tick,
};
use crate::tests::{content, edited_packs, put_in};
use crate::{Command, CommandError, Event, EventKind, Game};

fn def(id: &str) -> MissionDefId {
    MissionDefId::new(id).unwrap()
}

/// A hub game on `db` with the stand-in created hero [1] (level 13), after
/// one tick, so the board is drawn.
fn hub_on(db: Arc<ContentDb>, seed: u64) -> Game {
    let mut game = Game::new(db, seed);
    put_in(&mut game, Phase::Hub);
    game.state.ids.next_hero = 2;
    game.tick();
    game.drain_events();
    game
}

fn hub(seed: u64) -> Game {
    hub_on(content(), seed)
}

/// A roster hero at `level` with no gear.
fn add(game: &mut Game, level: u8) -> HeroId {
    let id = game.state.ids.hero();
    let mut h = Hero::stand_in("spec:warrior.protection", level);
    h.id = id;
    h.name = format!("Hero{}", id.0);
    h.race = RaceId::new("race:orc").unwrap();
    h.faction = Faction::Horde;
    h.origin = Origin::Recruited {
        run: RunId(1),
        tick: Tick(0),
    };
    let guild = game.state.guild.as_mut().unwrap();
    guild.roster.push(id);
    guild.heroes.insert(id, h);
    id
}

/// Puts `id` on the board if it is not there.
fn offer(game: &mut Game, id: &str) {
    let board = &mut game.state.guild.as_mut().unwrap().mission_board;
    if !board.offers.contains(&def(id)) {
        board.offers.push(def(id));
    }
}

fn start(game: &mut Game, id: &str, heroes: &[HeroId]) -> Result<(), CommandError> {
    game.apply(Command::StartMission {
        mission: def(id),
        heroes: heroes.to_vec(),
    })
}

fn missions(game: &Game) -> &[ActiveMission] {
    &game.state.guild.as_ref().unwrap().missions
}

fn level(game: &Game, id: HeroId) -> (u8, u64) {
    let h = &game.state.guild.as_ref().unwrap().heroes[&id];
    (h.level, h.xp)
}

/// The first ready mission (`now >= ends`), if any.
fn ready(game: &Game) -> Option<MissionId> {
    let now = game.now();
    missions(game).iter().find(|m| now >= m.ends).map(|m| m.id)
}

/// Collects the first ready mission and returns the events it emitted.
fn collect_ready(game: &mut Game) -> Vec<Event> {
    let mission = ready(game).expect("a ready mission");
    game.apply(Command::CollectMission { mission }).unwrap();
    game.drain_events()
}

/// Ticks until a mission is ready, collects it, and returns its
/// `MissionFinished` (`[GUILD-050]`, `[GUILD-051]`).
fn tick_to_finish(game: &mut Game, limit: u64) -> Event {
    for _ in 0..limit {
        game.tick();
        if ready(game).is_some() {
            game.drain_events();
            return collect_ready(game)
                .into_iter()
                .find(|e| matches!(e.kind, EventKind::MissionFinished { .. }))
                .expect("Collect emits MissionFinished");
        }
        game.drain_events();
    }
    panic!("no mission ready in {limit} ticks");
}

/// Base content with the bounty board's odds and the tuning's floors set so
/// the outcome is certain.
fn forced(fail_bp: u32, crit_bp: u32, fail_min: u32) -> Arc<ContentDb> {
    edited_packs(&["../../content/base"], move |path, v| {
        if path == "missions.json" {
            for m in v["items"].as_array_mut().unwrap() {
                if m["id"].as_str().is_some_and(|s| s.starts_with("mission:")) {
                    m["fail_bp"] = fail_bp.into();
                    m["crit_bp"] = crit_bp.into();
                }
            }
        }
        if path == "tuning/guild.json" {
            let t = &mut v["items"][0]["missions"];
            t["fail_bp_min"] = fail_min.into();
            t["crit_bp_max"] = 10_000.into();
        }
    })
}

// [GUILD-040] StartMission is refused, changing nothing, for a def not on the
// board, the wrong hero count, a hero named twice or off the roster, a busy
// hero, and a hero below the level, in that order; it is accepted otherwise.
#[test]
fn start_mission_rejects_busy_unknown_low_level_and_bad_counts() {
    let mut game = hub(11);
    let low = add(&mut game, 5);
    let (a, b, c) = (HeroId(1), add(&mut game, 20), add(&mut game, 20));
    game.state
        .guild
        .as_mut()
        .unwrap()
        .mission_board
        .offers
        .clear();
    let before = game.state_hash();
    assert_eq!(
        start(&mut game, "mission:bounty_board", &[a]),
        Err(CommandError::MissionNotOffered(
            "mission:bounty_board".into()
        ))
    );
    offer(&mut game, "mission:bounty_board");
    offer(&mut game, "mission:alchemy");
    let before_offers = game.state_hash();
    assert_ne!(before, before_offers);
    let count = |given| {
        Err(CommandError::MissionHeroCount {
            given,
            min: 1,
            max: 3,
        })
    };
    assert_eq!(start(&mut game, "mission:bounty_board", &[]), count(0));
    assert_eq!(
        start(&mut game, "mission:bounty_board", &[a, b, c, low]),
        count(4)
    );
    assert_eq!(
        start(&mut game, "mission:bounty_board", &[a, a]),
        Err(CommandError::DuplicateMember(a))
    );
    assert_eq!(
        start(&mut game, "mission:bounty_board", &[HeroId(99)]),
        Err(CommandError::NotInRoster(HeroId(99)))
    );
    assert_eq!(
        start(&mut game, "mission:alchemy", &[low]),
        Err(CommandError::HeroBelowMissionLevel {
            hero: low,
            min_level: 10
        })
    );
    assert_eq!(
        game.state_hash(),
        before_offers,
        "rejections change nothing"
    );
    assert!(game.drain_events().is_empty());

    start(&mut game, "mission:bounty_board", &[b, c]).unwrap();
    let now = game.now();
    assert_eq!(
        game.drain_events()
            .into_iter()
            .map(|e| e.kind)
            .collect::<Vec<_>>(),
        vec![EventKind::MissionStarted {
            mission: MissionId(1),
            def: "mission:bounty_board".into(),
            heroes: vec![b, c],
            ends: Tick(now.0 + 6000),
        }]
    );
    assert_eq!(missions(&game).len(), 1);
    assert_eq!(
        start(&mut game, "mission:alchemy", &[b]),
        Err(CommandError::HeroBusy(b))
    );
    // Not during a run (spec 03 `[SIM-031]`).
    let mut run = hub(12);
    put_in(&mut run, Phase::Walking);
    assert!(matches!(
        start(&mut run, "mission:bounty_board", &[HeroId(1)]),
        Err(CommandError::WrongPhase { .. })
    ));
}

// [GUILD-048] Starting a mission takes its offer off the board until the next
// redraw; a recall does not bring it back.
#[test]
fn starting_takes_the_offer() {
    let mut game = hub(13);
    let h = add(&mut game, 20);
    offer(&mut game, "mission:bounty_board");
    let n = game
        .state
        .guild
        .as_ref()
        .unwrap()
        .mission_board
        .offers
        .len();
    start(&mut game, "mission:bounty_board", &[h]).unwrap();
    let board = &game.state.guild.as_ref().unwrap().mission_board;
    assert_eq!(board.offers.len(), n - 1);
    assert!(!board.offers.contains(&def("mission:bounty_board")));
    game.apply(Command::RecallMission {
        mission: MissionId(1),
    })
    .unwrap();
    assert_eq!(
        start(&mut game, "mission:bounty_board", &[h]),
        Err(CommandError::MissionNotOffered(
            "mission:bounty_board".into()
        ))
    );
}

// [GUILD-048] The board is redrawn on the first tick at or after `refreshes`,
// then every `board_refresh_ticks`: `board_size` distinct offers among defs at
// or below the top level, by weight, without replacement.
#[test]
fn board_redraws_on_time_by_weight_without_replacement() {
    let db = content();
    let t = db.tuning().guild.missions.clone();
    let mut game = hub(14);
    let board = game.state.guild.as_ref().unwrap().mission_board.clone();
    assert_eq!(board.offers.len(), usize::from(t.board_size));
    assert_eq!(board.refreshes, Tick(1 + u64::from(t.board_refresh_ticks)));
    let mut seen = board.offers.clone();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), board.offers.len(), "no repeats");
    // The stand-in hero is level 13: nothing above it is offered.
    for o in &board.offers {
        assert!(db.by_id(o).unwrap().min_level <= 13, "{o:?}");
    }
    // Nothing changes until the refresh tick, which emits the new board.
    while game.now().0 + 1 < board.refreshes.0 {
        game.tick();
    }
    assert!(
        game.drain_events()
            .iter()
            .all(|e| !matches!(e.kind, EventKind::MissionBoardRefreshed { .. }))
    );
    game.tick();
    let refreshed: Vec<_> = game
        .drain_events()
        .into_iter()
        .filter_map(|e| match e.kind {
            EventKind::MissionBoardRefreshed { offers, refreshes } => Some((offers, refreshes)),
            _ => None,
        })
        .collect();
    assert_eq!(refreshed.len(), 1);
    let new = &game.state.guild.as_ref().unwrap().mission_board;
    assert_eq!(
        refreshed[0].0,
        new.offers
            .iter()
            .map(|o| o.as_str().to_owned())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        new.refreshes,
        Tick(board.refreshes.0 + u64::from(t.board_refresh_ticks))
    );

    // By weight: with one def weighted overwhelmingly, it is the first drawn
    // offer on every board (after the always-offered Recruitment Drive).
    let db = edited_packs(&["../../content/base"], |path, v| {
        if path == "missions.json" {
            for m in v["items"].as_array_mut().unwrap() {
                if m["id"] == "mission:skin_and_sell" {
                    m["board_weight"] = 1_000_000.into();
                }
            }
        }
    });
    for seed in 0..8 {
        let game = hub_on(db.clone(), seed);
        let offers = &game.state.guild.as_ref().unwrap().mission_board.offers;
        assert_eq!(offers[0], def("mission:recruitment_drive"), "seed {seed}");
        assert_eq!(offers[1], def("mission:skin_and_sell"), "seed {seed}");
    }
}

fn board(game: &Game) -> &[MissionDefId] {
    &game.state.guild.as_ref().unwrap().mission_board.offers
}

// [GUILD-049] A `board_always` def is on every board it is eligible for,
// first, with `board_size` distinct offers; the next refresh keeps it.
#[test]
fn board_always_def_is_on_every_board() {
    let size = usize::from(content().tuning().guild.missions.board_size);
    let drive = def("mission:recruitment_drive");
    for seed in 0..32 {
        let mut game = hub(seed);
        let check = |offers: &[MissionDefId], when: &str| {
            assert_eq!(offers.len(), size, "seed {seed} {when}");
            assert_eq!(offers[0], drive, "seed {seed} {when}");
            let mut seen = offers.to_vec();
            seen.sort();
            seen.dedup();
            assert_eq!(seen.len(), size, "seed {seed} {when}: no repeats");
        };
        check(board(&game), "new game");
        let refreshes = game.state.guild.as_ref().unwrap().mission_board.refreshes;
        while game.now() < refreshes {
            game.tick();
        }
        assert!(game.now() >= refreshes);
        check(board(&game), "after a refresh");
    }
}

// [GUILD-049] Starting a `board_always` def keeps its offer, so another hero
// can start it too.
#[test]
fn starting_an_always_offer_keeps_it() {
    let mut game = hub(13);
    let a = add(&mut game, 13);
    let b = add(&mut game, 13);
    let n = board(&game).len();
    start(&mut game, "mission:recruitment_drive", &[a]).unwrap();
    assert_eq!(board(&game).len(), n);
    assert!(board(&game).contains(&def("mission:recruitment_drive")));
    start(&mut game, "mission:recruitment_drive", &[b]).unwrap();
    let ms = missions(&game);
    assert_eq!(ms.len(), 2);
    assert!(ms.iter().all(|m| m.def == def("mission:recruitment_drive")));
}

// [GUILD-041] A busy hero cannot join a run or be dismissed.
#[test]
fn busy_hero_cannot_start_a_run_or_be_dismissed() {
    let mut game = hub(15);
    let h = add(&mut game, 20);
    offer(&mut game, "mission:bounty_board");
    start(&mut game, "mission:bounty_board", &[h]).unwrap();
    assert_eq!(
        game.apply(Command::StartRun {
            dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            guild_members: vec![HeroId(1), h],
            modifiers: vec![],
        }),
        Err(CommandError::HeroBusy(h))
    );
    assert_eq!(
        game.apply(Command::DismissHero { hero: h }),
        Err(CommandError::HeroBusy(h))
    );
    let snap = game.snapshot();
    let view = snap.roster.iter().find(|v| v.id == h).unwrap();
    assert_eq!(view.busy, Some(MissionId(1)));
    assert_eq!(snap.guild.as_ref().unwrap().missions[0].ticks_left, 6000);
}

// [GUILD-042] [GUILD-050] A mission becomes ready on the first tick with
// `now >= ends`, in the hub and during a run; it stays active, its heroes
// stay busy, and nothing is drawn or paid until it is collected.
#[test]
fn mission_becomes_ready_on_its_end_tick_in_hub_and_during_a_run() {
    let mut game = hub(16);
    let h = add(&mut game, 20);
    offer(&mut game, "mission:bounty_board");
    start(&mut game, "mission:bounty_board", &[h]).unwrap();
    let ends = missions(&game)[0].ends;
    let e = tick_to_finish(&mut game, 7000);
    assert_eq!(e.tick, ends, "ready on its end tick, collected there");
    assert!(missions(&game).is_empty());
    assert_eq!(game.state.guild.as_ref().unwrap().mission_of(h), None);

    // During a run: the clock moves the mission on whatever the phase, and
    // it waits, ready, for the hub.
    let mut game = hub(17);
    let h = add(&mut game, 20);
    game.apply(Command::SetAutoPick { enabled: true }).unwrap();
    let id = game.state.ids.mission();
    let now = game.now();
    game.state
        .guild
        .as_mut()
        .unwrap()
        .missions
        .push(ActiveMission {
            id,
            def: def("mission:bounty_board"),
            heroes: vec![h],
            started: now,
            ends: Tick(now.0 + 50),
        });
    game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        guild_members: vec![HeroId(1)],
        modifiers: vec![],
    })
    .unwrap();
    for _ in 0..200 {
        game.tick();
        assert!(
            !game
                .drain_events()
                .iter()
                .any(|e| matches!(e.kind, EventKind::MissionFinished { .. })),
            "never paid by the clock"
        );
    }
    assert!(game.state.run.is_some(), "still in the run");
    assert_eq!(ready(&game), Some(id));
    assert_eq!(
        game.state
            .guild
            .as_ref()
            .unwrap()
            .mission_of(h)
            .map(|m| m.id),
        Some(id)
    );
    assert!(game.check_invariants().is_empty());
}

// [GUILD-050] A ready mission pays nothing and draws nothing until
// collected; its heroes stay busy.
#[test]
fn mission_waits_ready_and_pays_nothing_until_collected() {
    let mut game = hub(23);
    let h = add(&mut game, 20);
    offer(&mut game, "mission:skin_and_sell");
    start(&mut game, "mission:skin_and_sell", &[h]).unwrap();
    let ends = missions(&game)[0].ends;
    while game.now() < ends {
        game.tick();
    }
    game.drain_events();
    let streams = |g: &Game| serde_json::to_value(&g.state.rng).unwrap();
    let mission_draws = streams(&game)[Stream::Mission.name()].clone();
    let snapshot = |g: &Game| {
        let guild = g.state.guild.as_ref().unwrap();
        (guild.gold_copper, guild.bank.items.len(), level(g, h))
    };
    let before = snapshot(&game);
    // Short of the next board redraw, so the `mission` stream is quiet.
    for _ in 0..100 {
        game.tick();
    }
    assert!(
        !game
            .drain_events()
            .iter()
            .any(|e| matches!(e.kind, EventKind::MissionFinished { .. }))
    );
    assert_eq!(ready(&game), Some(MissionId(1)));
    assert_eq!(snapshot(&game), before);
    assert_eq!(streams(&game)[Stream::Mission.name()], mission_draws);
    assert_eq!(
        game.apply(Command::StartRun {
            dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
            guild_members: vec![HeroId(1), h],
            modifiers: vec![],
        }),
        Err(CommandError::HeroBusy(h))
    );
}

// [GUILD-051] [SIM-003] Collect is refused, changing nothing, for an unknown
// mission and for one that is not ready yet.
#[test]
fn collect_rejects_unknown_and_not_ready() {
    let mut game = hub(24);
    let h = add(&mut game, 20);
    offer(&mut game, "mission:bounty_board");
    start(&mut game, "mission:bounty_board", &[h]).unwrap();
    game.drain_events();
    let ends = missions(&game)[0].ends;
    let before = game.state_hash();
    assert_eq!(
        game.apply(Command::CollectMission {
            mission: MissionId(9)
        }),
        Err(CommandError::UnknownMission(MissionId(9)))
    );
    assert_eq!(
        game.apply(Command::CollectMission {
            mission: MissionId(1)
        }),
        Err(CommandError::MissionNotReady { ends })
    );
    assert_eq!(game.state_hash(), before);
    assert!(game.drain_events().is_empty());
}

// [GUILD-051] [SIM-021] Collect pays the mission, draws only the `mission`
// stream, and frees its heroes.
#[test]
fn collect_pays_and_frees_the_heroes() {
    let mut game = hub(18);
    let h = add(&mut game, 20);
    offer(&mut game, "mission:escort_caravan");
    let h2 = add(&mut game, 20);
    start(&mut game, "mission:escort_caravan", &[h, h2]).unwrap();
    let ends = missions(&game)[0].ends;
    while game.now() < ends {
        game.tick();
    }
    game.drain_events();
    let streams = |g: &Game| serde_json::to_value(&g.state.rng).unwrap();
    let before = streams(&game);
    let events = collect_ready(&mut game);
    assert!(events.iter().any(
        |e| matches!(e.kind, EventKind::MissionFinished { mission, .. } if mission == MissionId(1))
    ));
    assert!(missions(&game).is_empty());
    let after = streams(&game);
    for s in Stream::ALL {
        let same = before[s.name()] == after[s.name()];
        assert_eq!(same, s != Stream::Mission, "{}", s.name());
    }
    game.apply(Command::StartRun {
        dungeon: DungeonId::new("dungeon:ragefire_chasm").unwrap(),
        guild_members: vec![h, h2],
        modifiers: vec![],
    })
    .unwrap();
}

// [GUILD-044] Recall refuses a ready mission, changing nothing.
#[test]
fn recall_refuses_a_ready_mission() {
    let mut game = hub(25);
    let h = add(&mut game, 20);
    offer(&mut game, "mission:bounty_board");
    start(&mut game, "mission:bounty_board", &[h]).unwrap();
    let ends = missions(&game)[0].ends;
    while game.now() < ends {
        game.tick();
    }
    game.drain_events();
    let before = game.state_hash();
    assert_eq!(
        game.apply(Command::RecallMission {
            mission: MissionId(1)
        }),
        Err(CommandError::MissionReady(MissionId(1)))
    );
    assert_eq!(game.state_hash(), before);
    assert_eq!(ready(&game), Some(MissionId(1)));
}

/// Sends `h` on the bounty board in a game on `db`, finishes it, and returns
/// the outcome and the XP it gave.
fn bounty(db: Arc<ContentDb>, level_of: u8) -> (MissionOutcome, u64, u64) {
    let mut game = hub_on(db.clone(), 19);
    let h = add(&mut game, level_of);
    offer(&mut game, "mission:bounty_board");
    start(&mut game, "mission:bounty_board", &[h]).unwrap();
    let e = tick_to_finish(&mut game, 7000);
    let EventKind::MissionFinished {
        outcome,
        xp,
        gold_copper,
        ..
    } = e.kind
    else {
        unreachable!()
    };
    assert_eq!(gold_copper, 0, "the bounty board pays no gold");
    let need = crate::progression::xp_next(&db.tuning().progression, level_of);
    assert_eq!(xp.len(), 1);
    assert_eq!(level(&game, h).1, xp[0].amount, "no level crossed");
    (outcome, xp[0].amount, need)
}

// [GUILD-043] A quest mission gives each hero `xp_bp_of_level` of their own
// `xp_next`, scaled by the outcome: `fail_reward_bp` on a failure, 10000 on a
// success, `crit_reward_bp` on a critical.
#[test]
fn quest_mission_awards_xp_share_and_failure_scales_it() {
    let (o, xp, need) = bounty(forced(0, 0, 0), 20);
    assert_eq!(o, MissionOutcome::Success);
    assert_eq!(xp, need * 3000 / 10_000);
    let (o, xp, need) = bounty(forced(10_000, 0, 10_000), 20);
    assert_eq!(o, MissionOutcome::Failed);
    assert_eq!(xp, need * 3000 / 10_000 * 2500 / 10_000);
    let (o, xp, need) = bounty(forced(0, 10_000, 0), 20);
    assert_eq!(o, MissionOutcome::Critical);
    assert_eq!(xp, need * 3000 / 10_000 * 20_000 / 10_000);
}

// [GUILD-043] Gold is one draw per hero in `copper_per_level` times that
// hero's level, summed, then scaled by the outcome; it goes to the guild,
// not to the run gold totals.
#[test]
fn gold_mission_scales_with_level() {
    let db = forced(0, 0, 0);
    let [lo, hi] = db
        .by_id(&def("mission:skin_and_sell"))
        .unwrap()
        .rewards
        .copper_per_level
        .unwrap();
    for lvl in [5u8, 30] {
        let mut game = hub_on(db.clone(), 20);
        let (a, b) = (add(&mut game, lvl), add(&mut game, lvl));
        offer(&mut game, "mission:skin_and_sell");
        let gold_before = game.state.guild.as_ref().unwrap().gold_copper;
        let totals_before = game.state.guild.as_ref().unwrap().totals;
        start(&mut game, "mission:skin_and_sell", &[a, b]).unwrap();
        let e = tick_to_finish(&mut game, 10_000);
        let EventKind::MissionFinished { gold_copper, .. } = e.kind else {
            unreachable!()
        };
        let per = u64::from(lvl);
        assert!(
            (2 * u64::from(lo) * per..=2 * u64::from(hi) * per).contains(&gold_copper),
            "level {lvl}: {gold_copper}"
        );
        assert_eq!(gold_copper % per, 0);
        let guild = game.state.guild.as_ref().unwrap();
        assert_eq!(guild.gold_copper, gold_before + gold_copper);
        assert_eq!(guild.totals, totals_before);
    }
}

// [GUILD-044] Recall ends a mission at once with no draw and no reward.
#[test]
fn recall_frees_heroes_with_no_reward_and_no_draw() {
    let mut game = hub(21);
    let h = add(&mut game, 20);
    offer(&mut game, "mission:skin_and_sell");
    start(&mut game, "mission:skin_and_sell", &[h]).unwrap();
    game.drain_events();
    let rng = serde_json::to_value(&game.state.rng).unwrap();
    let (gold, xp) = (
        game.state.guild.as_ref().unwrap().gold_copper,
        level(&game, h),
    );
    assert_eq!(
        game.apply(Command::RecallMission {
            mission: MissionId(9)
        }),
        Err(CommandError::UnknownMission(MissionId(9)))
    );
    game.apply(Command::RecallMission {
        mission: MissionId(1),
    })
    .unwrap();
    assert_eq!(
        game.drain_events()
            .into_iter()
            .map(|e| e.kind)
            .collect::<Vec<_>>(),
        vec![EventKind::MissionRecalled {
            mission: MissionId(1),
            heroes: vec![h],
        }]
    );
    assert!(missions(&game).is_empty());
    assert_eq!(serde_json::to_value(&game.state.rng).unwrap(), rng);
    assert_eq!(game.state.guild.as_ref().unwrap().gold_copper, gold);
    assert_eq!(level(&game, h), xp);
    // The hero is free again.
    offer(&mut game, "mission:bounty_board");
    start(&mut game, "mission:bounty_board", &[h]).unwrap();
}

// [GUILD-046] Missions never award guild XP.
#[test]
fn missions_never_change_guild_xp() {
    let mut game = hub_on(forced(0, 10_000, 0), 22);
    let h = add(&mut game, 20);
    offer(&mut game, "mission:bounty_board");
    let (xp, lvl) = {
        let g = game.state.guild.as_ref().unwrap();
        (g.xp, g.level)
    };
    start(&mut game, "mission:bounty_board", &[h]).unwrap();
    tick_to_finish(&mut game, 7000);
    let g = game.state.guild.as_ref().unwrap();
    assert_eq!((g.xp, g.level), (xp, lvl));
}

// [GUILD-043] [PROG-002] XP that crosses a level goes through
// `progression::gain`: the level rises and the event lists it.
#[test]
fn mission_xp_can_level_a_hero() {
    let db = forced(0, 10_000, 0);
    let mut game = hub_on(db.clone(), 23);
    let h = add(&mut game, 20);
    // Nearly levelled: a critical bounty (60% of a level) crosses it.
    let need = crate::progression::xp_next(&db.tuning().progression, 20);
    game.state
        .guild
        .as_mut()
        .unwrap()
        .heroes
        .get_mut(&h)
        .unwrap()
        .xp = need - 1;
    offer(&mut game, "mission:bounty_board");
    start(&mut game, "mission:bounty_board", &[h]).unwrap();
    let e = tick_to_finish(&mut game, 7000);
    let EventKind::MissionFinished { xp, .. } = e.kind else {
        unreachable!()
    };
    assert_eq!(xp[0].levels, vec![21]);
    assert_eq!(level(&game, h).0, 21);
}

// [ARCH-040] The odds the tab shows: the def's fail, less the level and
// extra-hero bonuses, floored; crit capped; the three sum to 10000.
#[test]
fn odds_follow_the_tuning() {
    let db = content();
    let mut game = hub(24);
    let (l1, l20, l20b) = (add(&mut game, 1), add(&mut game, 20), add(&mut game, 20));
    let odds = |heroes: &[HeroId]| {
        crate::mission_odds(&db, &game.state, &def("mission:escort_caravan"), heroes).unwrap()
    };
    // Escort: min level 15, 2 heroes, fail 2500, crit 1000.
    let base = odds(&[l20, l20b]);
    // Mean 20 is 5 over: 2500 - 5 * 200 = 1500.
    assert_eq!(base.fail_bp, 1500);
    assert_eq!(base.crit_bp, 1000);
    assert_eq!(base.success_bp, 7500);
    // A third hero at level 1 drags the mean to 13 (no level bonus) but adds
    // one extra hero: 2500 - 300.
    assert_eq!(odds(&[l20, l20b, l1]).fail_bp, 2200);
    assert!(crate::mission_odds(&db, &game.state, &def("mission:escort_caravan"), &[]).is_none());
    assert!(
        crate::mission_odds(
            &db,
            &game.state,
            &def("mission:escort_caravan"),
            &[HeroId(99)]
        )
        .is_none()
    );
}

/// Starts `id` with `heroes` on `db` (odds forced by the caller), runs it to
/// its end, and returns the finish event's kind and the game.
fn run_mission(
    db: Arc<ContentDb>,
    id: &str,
    levels: &[u8],
    seed: u64,
) -> (EventKind, Game, Vec<HeroId>) {
    let mut game = hub_on(db, seed);
    let heroes: Vec<HeroId> = levels.iter().map(|&l| add(&mut game, l)).collect();
    offer(&mut game, id);
    start(&mut game, id, &heroes).unwrap();
    let e = tick_to_finish(&mut game, 20_000);
    (e.kind, game, heroes)
}

fn bank(game: &Game) -> &[ItemInstance] {
    &game.state.guild.as_ref().unwrap().bank.items
}

fn finished_items(kind: &EventKind) -> (MissionOutcome, Vec<ItemInstanceId>, Option<HeroId>) {
    let EventKind::MissionFinished {
        outcome,
        items,
        recruit,
        ..
    } = kind
    else {
        unreachable!()
    };
    (*outcome, items.clone(), *recruit)
}

// [GUILD-043] A tradeskill mission's gear pick makes `random_gear` of its
// armor types at the highest `required_level` at or below the hero's level,
// one per `count` on a success.
#[test]
fn tradeskill_mission_makes_items_of_its_armor_type_at_hero_level() {
    let db = forced(0, 0, 0);
    for lvl in [30u8, 45, 60] {
        let (kind, game, _) = run_mission(db.clone(), "mission:leatherworking", &[lvl], 30);
        let (outcome, items, _) = finished_items(&kind);
        assert_eq!(outcome, MissionOutcome::Success);
        assert_eq!(items.len(), 1, "count 1 on a success");
        let top = db
            .table::<idle_content::id::kind::Item>()
            .iter()
            .map(|(_, i)| i)
            .filter(|i| {
                crate::loot::gear::is_random_gear(i)
                    && i.armor_type == ArmorType::Leather
                    && i.required_level <= lvl
            })
            .map(|i| i.required_level)
            .max()
            .unwrap();
        let item = bank(&game).iter().find(|i| i.id == items[0]).unwrap();
        let def = db.by_id(&item.def).unwrap();
        assert!(crate::loot::gear::is_random_gear(def), "{}", item.def);
        assert_eq!(def.armor_type, ArmorType::Leather);
        assert_eq!(def.required_level, top, "level {lvl}");
        assert_eq!(item.count, 1);
    }
}

// [GUILD-043] The alchemy mission rolls its loot table on stream `mission`:
// one elixir of the table, 1-3 of it.
#[test]
fn alchemy_mission_rolls_its_loot_table() {
    let db = forced(0, 0, 0);
    let table = db
        .by_id(&idle_content::id::LootId::new("loot:mission.alchemy").unwrap())
        .unwrap();
    let brewed: Vec<_> = table
        .entries
        .iter()
        .filter_map(|e| e.item.clone())
        .collect();
    for seed in 40..44 {
        let (kind, game, _) = run_mission(db.clone(), "mission:alchemy", &[20], seed);
        let (outcome, items, _) = finished_items(&kind);
        assert_eq!(outcome, MissionOutcome::Success);
        assert_eq!(items.len(), 1, "one group, one entry");
        let item = bank(&game).iter().find(|i| i.id == items[0]).unwrap();
        assert!(brewed.contains(&item.def), "{}", item.def);
        assert!((1..=3).contains(&item.count));
    }
}

// [GUILD-043] A critical success rolls the loot table and the gear pick
// twice.
#[test]
fn critical_rolls_items_twice() {
    let db = forced(0, 10_000, 0);
    let (kind, _, _) = run_mission(db.clone(), "mission:leatherworking", &[40], 31);
    let (outcome, items, _) = finished_items(&kind);
    assert_eq!(outcome, MissionOutcome::Critical);
    assert_eq!(items.len(), 2);
    let (kind, _, _) = run_mission(db, "mission:alchemy", &[40], 32);
    let (outcome, items, _) = finished_items(&kind);
    assert_eq!(outcome, MissionOutcome::Critical);
    assert_eq!(items.len(), 2);
}

// [GUILD-043] A failed mission gives no items and no recruit.
#[test]
fn failed_mission_gives_no_items() {
    let db = forced(10_000, 0, 10_000);
    for id in [
        "mission:leatherworking",
        "mission:alchemy",
        "mission:recruitment_drive",
    ] {
        let (kind, game, _) = run_mission(db.clone(), id, &[40], 33);
        let (outcome, items, recruit) = finished_items(&kind);
        assert_eq!(outcome, MissionOutcome::Failed, "{id}");
        assert!(items.is_empty(), "{id}");
        assert!(recruit.is_none(), "{id}");
        assert!(bank(&game).is_empty(), "{id}");
        assert!(
            game.state
                .guild
                .as_ref()
                .unwrap()
                .pending_invites
                .is_empty()
        );
    }
}

// [GUILD-047] Mission items go to the guild bank, unbound, never to a hero.
#[test]
fn mission_items_go_to_the_bank() {
    let (kind, game, heroes) = run_mission(forced(0, 0, 0), "mission:treasure_hunt", &[40, 40], 34);
    let (_, items, _) = finished_items(&kind);
    assert!(!items.is_empty());
    let ids: Vec<ItemInstanceId> = bank(&game).iter().map(|i| i.id).collect();
    assert_eq!(ids, items);
    assert!(bank(&game).iter().all(|i| i.bound_to.is_none()));
    let guild = game.state.guild.as_ref().unwrap();
    for h in heroes {
        assert!(guild.heroes[&h].inventory.is_empty());
        assert!(guild.heroes[&h].equipment.is_empty());
    }
}

/// The recruitment drive with a certain success for heroes at `levels`,
/// ended on the next tick after `before` has run.
fn recruit_drive(levels: &[u8], before: impl FnOnce(&mut Game)) -> (Game, Vec<Event>) {
    let mut game = hub_on(forced(0, 0, 0), 35);
    let heroes: Vec<HeroId> = levels.iter().map(|&l| add(&mut game, l)).collect();
    offer(&mut game, "mission:recruitment_drive");
    start(&mut game, "mission:recruitment_drive", &heroes).unwrap();
    game.drain_events();
    let now = game.state.tick;
    game.state.guild.as_mut().unwrap().missions[0].ends = Tick(now.0 + 1);
    before(&mut game);
    game.tick();
    let mut events = game.drain_events();
    events.extend(collect_ready(&mut game));
    (game, events)
}

// [GUILD-045] [GUILD-012] A successful recruitment drive queues one generated
// hero as a candidate with no source run and `Origin::Mission`, never on the
// roster; `CandidateQueued` comes before `MissionFinished`.
#[test]
fn recruit_mission_queues_one_candidate_never_the_roster() {
    let mut roster = 0;
    let (game, events) = recruit_drive(&[20, 23], |g| {
        roster = g.state.guild.as_ref().unwrap().roster.len();
    });
    let guild = game.state.guild.as_ref().unwrap();
    assert_eq!(guild.roster.len(), roster, "never the roster");
    assert_eq!(guild.pending_invites.len(), 1);
    let c = &guild.pending_invites[0];
    assert_eq!(c.source_run, None);
    assert_eq!(c.mission, Some(def("mission:recruitment_drive")));
    assert!(matches!(
        &c.hero.origin,
        Origin::Mission { mission, .. } if *mission == def("mission:recruitment_drive")
    ));
    // Base: floor of the mean (21), within `level_jitter`.
    let jitter = game.content().tuning().guild.level_jitter;
    assert!(
        (21 - jitter..=21 + jitter).contains(&c.hero.level),
        "{}",
        c.hero.level
    );
    let queued = events
        .iter()
        .position(|e| {
            e.kind
                == EventKind::CandidateQueued {
                    hero: c.hero.id,
                    run: None,
                }
        })
        .expect("queued");
    let finished = events
        .iter()
        .position(|e| matches!(e.kind, EventKind::MissionFinished { recruit, .. } if recruit == Some(c.hero.id)))
        .expect("finished with the recruit");
    assert!(queued < finished);
}

// [GUILD-045] [GUILD-024] A mission recruit joining a full queue drops the
// oldest candidate.
#[test]
fn recruit_overflow_drops_the_oldest() {
    let (game, events) = recruit_drive(&[20], |g| {
        let max = g.content().tuning().guild.pending_invites_max;
        let guild = g.state.guild.as_mut().unwrap();
        for i in 0..u64::from(max) {
            let mut h = Hero::stand_in("spec:priest.holy", 14);
            h.id = HeroId(500 + i);
            h.name = format!("Queued{i}");
            guild.pending_invites.push(Candidate {
                hero: h,
                source_run: Some(RunId(9000 + i)),
                mission: None,
                queued_tick: Tick(0),
            });
        }
    });
    let guild = game.state.guild.as_ref().unwrap();
    let max = usize::from(game.content().tuning().guild.pending_invites_max);
    assert_eq!(guild.pending_invites.len(), max);
    assert!(
        guild
            .pending_invites
            .iter()
            .all(|c| c.hero.id != HeroId(500))
    );
    assert!(guild.pending_invites.last().unwrap().mission.is_some());
    assert!(events.iter().any(|e| e.kind
        == EventKind::CandidateDropped {
            hero: HeroId(500),
            reason: DropReason::Overflow
        }));
}

// [GUILD-045] [GUILD-020] Accepting a mission candidate keeps
// `Origin::Mission`, removes no other candidate (it has no siblings) and
// marks no run's record.
#[test]
fn accepting_a_mission_candidate_keeps_mission_origin() {
    let (mut game, _) = recruit_drive(&[20], |g| {
        let guild = g.state.guild.as_mut().unwrap();
        let mut h = Hero::stand_in("spec:priest.holy", 14);
        h.id = HeroId(600);
        h.name = "Other".into();
        h.origin = Origin::Mission {
            mission: def("mission:recruitment_drive"),
            tick: Tick(0),
        };
        guild.pending_invites.push(Candidate {
            hero: h,
            source_run: None,
            mission: Some(def("mission:recruitment_drive")),
            queued_tick: Tick(0),
        });
    });
    // Nothing is asked (issue #65): the player accepts the hand-placed
    // mission candidate; the drive's own recruit stays queued.
    assert!(game.pending_choice().is_none());
    let recruit = game.state.guild.as_ref().unwrap().pending_invites[1]
        .hero
        .id;
    game.apply(Command::AnswerCandidate {
        hero: HeroId(600),
        accept: true,
        dismiss: None,
    })
    .unwrap();
    let guild = game.state.guild.as_ref().unwrap();
    assert!(guild.roster.contains(&HeroId(600)));
    assert!(matches!(
        guild.heroes[&HeroId(600)].origin,
        Origin::Mission { .. }
    ));
    assert_eq!(guild.pending_invites.len(), 1, "no sibling removed");
    assert_eq!(guild.pending_invites[0].hero.id, recruit);
    assert!(guild.history.iter().all(|r| r.recruited.is_none()));
    assert!(game.drain_events().iter().any(|e| matches!(
        e.kind,
        EventKind::HeroRecruited {
            hero: HeroId(600),
            from_run: None,
            ..
        }
    )));
}

// [GUILD-053] [GUILD-054] [GUILD-045] With auto-pick on, a mission recruit
// waits for the player (issue #64), and nothing waits on it (issue #65): ticks
// move the clock, nothing is asked, the candidate stays queued, and the
// player's `AnswerCandidate` puts it on the roster with `Origin::Mission`.
#[test]
fn auto_pick_leaves_a_mission_recruit_to_the_player() {
    let (mut game, _) = recruit_drive(&[20], |g| g.state.settings.auto_pick = true);
    let before = game.now();
    for _ in 0..20 {
        game.tick();
    }
    assert_eq!(game.now().0, before.0 + 20, "time runs");
    assert!(game.pending_choice().is_none(), "nothing is asked");
    let events = game.drain_events();
    assert!(
        events.iter().all(|e| !matches!(
            e.kind,
            EventKind::CandidateDropped { .. } | EventKind::ChoiceRequested { .. }
        )),
        "{events:?}"
    );
    let recruit = game.state.guild.as_ref().unwrap().pending_invites[0]
        .hero
        .id;
    game.apply(Command::AnswerCandidate {
        hero: recruit,
        accept: true,
        dismiss: None,
    })
    .unwrap();
    let guild = game.state.guild.as_ref().unwrap();
    assert!(guild.roster.contains(&recruit));
    assert!(matches!(
        guild.heroes[&recruit].origin,
        Origin::Mission { .. }
    ));
    assert!(guild.pending_invites.is_empty());
}

// [GUILD-054] [SIM-002] Issue #65: with auto-pick off and a recruit queued,
// the clock and a running mission go on: the mission becomes ready, no choice
// is ever pending, and the recruit is still queued.
#[test]
fn missions_tick_while_a_candidate_waits() {
    let (mut game, _) = recruit_drive(&[20], |_| {});
    assert!(!game.state.settings.auto_pick);
    assert_eq!(game.state.guild.as_ref().unwrap().pending_invites.len(), 1);
    let hero = add(&mut game, 20);
    offer(&mut game, "mission:bounty_board");
    start(&mut game, "mission:bounty_board", &[hero]).unwrap();
    let ends = missions(&game)[0].ends;
    let before = game.now();
    while game.now() < ends {
        game.tick();
        assert!(game.pending_choice().is_none());
    }
    assert!(game.now() > before);
    assert!(ready(&game).is_some(), "the mission is ready");
    assert_eq!(game.state.guild.as_ref().unwrap().pending_invites.len(), 1);
}

// [GUILD-053] [SIM-002] A candidate from an offline run is still answered by
// auto-pick, now within the first tick (ADR-0024 (1), issue #65 D1 (a)).
#[test]
fn auto_pick_still_answers_a_run_candidate() {
    let mut game = hub(35);
    game.state.settings.auto_pick = true;
    let mut h = Hero::stand_in("spec:priest.holy", 14);
    h.id = HeroId(600);
    h.name = "Runner".into();
    game.state
        .guild
        .as_mut()
        .unwrap()
        .pending_invites
        .push(Candidate {
            hero: h,
            source_run: Some(RunId(9000)),
            mission: None,
            queued_tick: Tick(0),
        });
    // The tick asks and answers by policy.
    game.tick();
    assert!(game.pending_choice().is_none());
    assert!(
        game.state
            .guild
            .as_ref()
            .unwrap()
            .pending_invites
            .is_empty()
    );
}
