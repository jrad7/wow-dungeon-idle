//! The pacer on a real run rather than a made-up stream.
//!
//! Tags: PRES-021, PRES-022, PRES-025.

use std::sync::Arc;

use idle_app::player::beat_of;
use idle_app::player::pacing::{MAX_LAG_TICKS, MAX_LEAD, Pacer};
use idle_content::ContentDb;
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
}

/// Plays a whole run through the pacer, as the player does, until the screen shows its end.
fn watch(content: &Arc<ContentDb>, speed: Speed) -> Watched {
    let mut game = game_in_a_run(content);
    let mut pacer = Pacer::new(None);
    let beat = |ability: &str| beat_of(content, ability);
    pacer.note_sim_tick(game.now().0);
    pacer.push(game.drain_events(), beat);

    let mut seen = Watched {
        frames: 0,
        ticks: 0,
        lag_peak_ticks: 0,
        compressed_frames: 0,
        out: Vec::new(),
    };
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
            pacer.push(game.drain_events(), beat);
            assert!(pacer.lead() <= MAX_LEAD, "lead {}", pacer.lead());
        }
        seen.lag_peak_ticks = seen.lag_peak_ticks.max(pacer.lag_us() / 100_000);
        seen.compressed_frames += u64::from(pacer.catchup().engaged());
        pacer.play(FRAME_US, speed);
        while let Some(released) = pacer.pop_due() {
            seen.out.push(released.event);
        }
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
