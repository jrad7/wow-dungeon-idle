//! The pacer on a real run rather than a made-up stream.
//!
//! Tags: PRES-021, PRES-022, PRES-025.

use std::sync::Arc;

use idle_app::player::beat_of;
use idle_app::player::pacing::{Beat, MAX_LAG_TICKS, MAX_LEAD, Pacer, factor};
use idle_content::ContentDb;
use idle_content::common::Faction;
use idle_content::id::DungeonId;
use idle_sim::harness::{self, HarnessParty};
use idle_sim::state::Speed;
use idle_sim::{Command, Event, EventKind, Game};

const FRAME_US: u64 = 16_667;

fn content() -> Arc<ContentDb> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
    Arc::new(idle_content::load_dir(path).expect("the base pack"))
}

fn create_hero() -> Command {
    serde_json::from_str(
        r#"{ "CreateHero": {
            "name": "Pacer", "race": "race:orc", "class": "class:warrior",
            "spec": "spec:warrior.protection",
            "appearance": { "gender": 0, "skin": 0, "face": 0, "hair_style": 0, "hair_color": 0, "facial_feature": 0 }
        } }"#,
    )
    .expect("the command parses")
}

fn start_run() -> Command {
    serde_json::from_str(
        r#"{ "StartRun": { "dungeon": "dungeon:ragefire_chasm", "guild_members": [1], "modifiers": [] } }"#,
    )
    .expect("the command parses")
}

/// A game walking RFC by auto-pick, with its opening events taken off.
fn game_in_a_run(content: &Arc<ContentDb>) -> Game {
    let mut game = Game::new(content.clone(), 1);
    game.apply(create_hero()).expect("hero");
    game.apply(Command::SetAutoPick { enabled: true })
        .expect("auto-pick");
    // Auto-pick answers the starter trait.
    while game.pending_choice().is_some() {
        game.tick();
    }
    game.apply(start_run()).expect("run");
    game
}

struct Watched {
    frames: u64,
    ticks: u64,
    lag_peak_ticks: u64,
    compressed_frames: u64,
    out: Vec<Event>,
    /// Sim ticks from the start to `RunFinished`, and those inside a fight (`CombatStarted` to
    /// `CombatEnded`); the rest is the walk, events and choices included.
    run_ticks: u64,
    fight_ticks: u64,
    fights: u64,
    /// Frames from `CombatStarted` on screen until `CombatEnded` and its `FightEnd` beat have played.
    fight_frames: u64,
    outcome: String,
}

/// Plays a whole run through the pacer, as the player does, until the screen shows its end.
fn watch(content: &Arc<ContentDb>, speed: Speed) -> Watched {
    watch_game(content, game_in_a_run(content), speed)
}

/// Plays the run `game` has just started, on simulated 60 fps frames at `speed`.
fn watch_game(content: &Arc<ContentDb>, mut game: Game, speed: Speed) -> Watched {
    let mut pacer = Pacer::new(None);
    let beat = |ability: &str| beat_of(content, ability);
    let start_tick = game.now().0;
    pacer.note_sim_tick(start_tick);
    pacer.push(game.drain_events(), beat);

    let mut seen = Watched {
        frames: 0,
        ticks: 0,
        lag_peak_ticks: 0,
        compressed_frames: 0,
        out: Vec::new(),
        run_ticks: 0,
        fight_ticks: 0,
        fights: 0,
        fight_frames: 0,
        outcome: String::new(),
    };
    let mut fight_from: Option<u64> = None;
    let mut on_screen_fight = false;
    let mut fight_end_left_us = 0u64;
    while !seen
        .out
        .iter()
        .any(|event| matches!(event.kind, EventKind::RunFinished { .. }))
    {
        seen.frames += 1;
        assert!(seen.frames < 2_000_000, "the run never ended on screen");
        pacer.earn(FRAME_US, speed);
        while pacer.spend_tick() {
            game.tick();
            seen.ticks += 1;
            pacer.note_sim_tick(game.now().0);
            let events = game.drain_events();
            for event in &events {
                match &event.kind {
                    EventKind::CombatStarted { .. } => fight_from = Some(event.tick.0),
                    EventKind::CombatEnded { .. } => {
                        let from = fight_from.take().expect("a fight ends after it starts");
                        seen.fight_ticks += event.tick.0 - from;
                        seen.fights += 1;
                    }
                    EventKind::RunFinished { outcome, .. } => {
                        seen.run_ticks = event.tick.0 - start_tick;
                        seen.outcome = format!("{outcome:?}");
                    }
                    _ => {}
                }
            }
            pacer.push(events, beat);
            assert!(pacer.lead() <= MAX_LEAD, "lead {}", pacer.lead());
        }
        seen.lag_peak_ticks = seen.lag_peak_ticks.max(pacer.lag_us() / 100_000);
        seen.compressed_frames += u64::from(pacer.catchup().engaged());
        pacer.play(FRAME_US, speed);
        while let Some(released) = pacer.pop_due() {
            match released.event.kind {
                EventKind::CombatStarted { .. } => on_screen_fight = true,
                EventKind::CombatEnded { .. } => {
                    on_screen_fight = false;
                    fight_end_left_us = Beat::FightEnd.padding_ms() * 1000;
                }
                _ => {}
            }
            seen.out.push(released.event);
        }
        if on_screen_fight || fight_end_left_us > 0 {
            seen.fight_frames += 1;
        }
        fight_end_left_us = fight_end_left_us.saturating_sub(FRAME_US * factor(speed));
        assert!(pacer.lead() <= MAX_LEAD, "lead {}", pacer.lead());
    }
    seen
}

// [PRES-021] [PRES-025] Every event of a real run comes out once and in (tick, seq) order, with the
// lead under its cap throughout and catch-up doing its work above MAX_LAG_TICKS. The numbers go to the
// test's output, as task 4.4.3 will want them.
#[test]
fn a_real_run_plays_in_order_with_the_lead_capped() {
    let content = content();
    let seen = watch(&content, Speed::X1);
    let order: Vec<(u64, u32)> = seen.out.iter().map(|e| (e.tick.0, e.seq)).collect();
    let mut sorted = order.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(order, sorted, "out of order, or shown twice");

    assert!(
        seen.lag_peak_ticks > MAX_LAG_TICKS,
        "{}",
        seen.lag_peak_ticks
    );
    assert!(seen.compressed_frames > 0);
    assert!(
        seen.compressed_frames < seen.frames,
        "a walk owes nothing, so catch-up lets go"
    );
    let watched_s = seen.frames * FRAME_US / 1_000_000;
    let sim_s = seen.ticks / 10;
    println!(
        "RFC seed 1: {} events, {sim_s} s of sim watched in {watched_s} s, lag peak {} ticks, compressed on {} of {} frames",
        seen.out.len(),
        seen.lag_peak_ticks,
        seen.compressed_frames,
        seen.frames,
    );
    // Padding stretches the fights, and the sim waits under `MAX_LEAD`: at spec 10 §4's starting values
    // this run takes 1.89× its sim time to watch. A guard against that getting much worse, not a
    // target, which is the owner's to judge by watching (hand-off 2).
    assert!(
        watched_s * 2 <= sim_s * 5,
        "{watched_s} s to watch {sim_s} s"
    );
}

// [PRES-022] The same run at 4× shows the same events in a quarter of the time, near enough.
#[test]
fn a_real_run_at_four_times_shows_the_same_events_faster() {
    let content = content();
    let slow = watch(&content, Speed::X1);
    let fast = watch(&content, Speed::X4);
    let shown = slow.out.len().min(fast.out.len());
    assert!(shown > 100, "{shown}");
    assert_eq!(slow.out[..shown], fast.out[..shown]);
    let ratio_bp = fast.frames * 10_000 / slow.frames;
    assert!(
        (2000..=3000).contains(&ratio_bp),
        "{ratio_bp} bp of 1×'s frames"
    );
}

/// Whole seconds, rounded.
fn secs(us: u64) -> u64 {
    (us + 500_000) / 1_000_000
}

fn ratio(watched_us: u64, sim_ticks: u64) -> String {
    let bp = watched_us * 10_000 / (sim_ticks.max(1) * 100_000);
    format!("{}.{:02}x", bp / 10_000, bp % 10_000 / 100)
}

// [PRES-021] Task 5.1.3: watch time per dungeon, walk and fights apart, for D3's record (spec 12's
// change log, idle-app's README). One seeded run of each v1 dungeon at 1x, a fresh party as D3 measures
// (`fresh_min_level`: the dungeon's lowest level, starter gear, Horde, auto-pick) through the harness, so
// no dungeon waits on another's clear. Measurement, not a target: the guard only catches a factor
// running away, as the RFC test above does.
#[test]
fn watch_time_per_dungeon() {
    let content = content();
    let mut rows = Vec::new();
    for (name, dungeon, seed) in [
        ("RFC", "dungeon:ragefire_chasm", 1),
        ("WC", "dungeon:wailing_caverns", 1),
        ("DM", "dungeon:deadmines", 1),
    ] {
        let id = DungeonId::new(dungeon).expect("the id");
        let level = content.by_id(&id).expect("the dungeon").level_range[0];
        let mut game = Game::new(content.clone(), seed);
        game.apply(Command::SetAutoPick { enabled: true })
            .expect("auto-pick");
        let party = HarnessParty {
            faction: Faction::Horde,
            level,
            specs: Vec::new(),
            gear: "starter".to_owned(),
        };
        harness::start_run(&mut game, &id, &party, None).expect("the run starts");
        let seen = watch_game(&content, game, Speed::X1);

        let watched_us = seen.frames * FRAME_US;
        let fight_us = seen.fight_frames * FRAME_US;
        let walk_us = watched_us - fight_us;
        let walk_ticks = seen.run_ticks - seen.fight_ticks;
        let row = format!(
            "| {name} | {seed} | {} | {} | {} / {} s | {} | {} / {} s | {} | {} / {} s | {} |",
            seen.outcome,
            seen.fights,
            seen.run_ticks,
            secs(watched_us),
            ratio(watched_us, seen.run_ticks),
            walk_ticks,
            secs(walk_us),
            ratio(walk_us, walk_ticks),
            seen.fight_ticks,
            secs(fight_us),
            ratio(fight_us, seen.fight_ticks),
        );
        rows.push(row);
        assert!(
            watched_us * 2 <= seen.run_ticks * 100_000 * 5,
            "{name}: {} s to watch {} ticks",
            watched_us / 1_000_000,
            seen.run_ticks
        );
    }
    println!(
        "| Dungeon | Seed | Outcome | Fights | Run ticks / watched | Factor | Walk ticks / watched | Factor | Fight ticks / watched | Factor |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|");
    for row in rows {
        println!("{row}");
    }
}
