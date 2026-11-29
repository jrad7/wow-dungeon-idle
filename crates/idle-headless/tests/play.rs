//! `idle-headless play`, the interactive text front end (spec 01 §4.6,
//! `[ARCH-050]`), driven by scripted stdin. Tags: ARCH-050, SIM-003,
//! SIM-040, SIM-060, SAVE-060.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn tmp(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    std::fs::create_dir_all(dir).unwrap();
    dir.join(name)
}

/// Runs `play ARGS` with `input` piped to stdin; returns stdout.
fn play(args: &[&str], input: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .current_dir(root())
        .arg("play")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(
        out.status.success(),
        "play failed: {}\n{text}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!text.contains("error:"), "a command failed:\n{text}");
    text
}

fn has(text: &str, needle: &str) {
    assert!(text.contains(needle), "missing `{needle}` in:\n{text}");
}

// [ARCH-050] [PRES-063] What the screens will read and set is reachable here: the three
// settings commands with a bad value refused, a hero's stats, an item's numbers, and
// the history a run leaves.
#[test]
fn the_screens_numbers_are_reachable() {
    let new_game = "create Thrall orc warrior protection\n1\n";
    let text = play(
        &["--seed", "1", "--instant"],
        &format!("{new_game}hero 1\nquit\n"),
    );
    has(&text, "  stats: armor ");
    let worn = text
        .split("equipment:\n")
        .nth(1)
        .and_then(|rest| rest.lines().next())
        .unwrap_or_else(|| panic!("no equipment in:\n{text}"));
    let id = worn
        .split_once('[')
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no item id in `{worn}`"));

    let text = play(
        &["--seed", "1", "--instant"],
        &format!(
            "{new_game}settings\nskip on\ncap 24\ncap 999\nautoequip on\nsettings\nitem {id}\n\
             auto on\nlog quiet\nstart rfc\n\n\nhistory\nquit\n"
        ),
    );
    has(
        &text,
        "skip combat off, offline cap 12 h, plan RepeatLast, auto-equip off",
    );
    has(&text, "skip combat on");
    has(&text, "offline cap 24 h");
    has(&text, "auto-equip on");
    has(
        &text,
        "rejected: an offline cap of 999 hours is outside 1..=168",
    );
    has(
        &text,
        "skip combat on, offline cap 24 h, plan RepeatLast, auto-equip on",
    );
    has(&text, &format!("[{id}] "));
    has(&text, "  icon ");
    has(&text, "  raw: ");
    has(&text, "  for Thrall: ");
    has(&text, "1 run(s): ");
    has(&text, "  Ragefire Chasm ");
}

// [ARCH-050] [SIM-040] a whole RFC run played by hand: the guild is
// founded, every choice (starter trait, boons, events, the invite) is
// answered by the player with auto-pick off, the summary is closed, the
// loot is in the heroes' bags ([PROG-058]), the game saves, time away is simulated offline, and
// gear moved off a hero into its own bags in one session is equipped again
// after a load ([PROG-058]).
#[test]
fn rfc_end_to_end_by_hand_then_save_away_and_load() {
    let save = tmp("play_rfc.json");
    let save = save.to_str().unwrap();
    let mut input = String::from("create Thrall orc warrior protection\n1\nlog quiet\nstart rfc\n");
    // Option 1 of every choice the run raises; extra lines at the summary
    // are answered "no choice is pending".
    input += &"1\n".repeat(40);
    input += &format!(
        "\nstatus\nheroes\nbank\nsave {save}\naway 8h\n{}\n\nhero 1\nunequip 1 main_hand\nsave\nquit\n",
        // Nobody joins during the away (ADR-0024 (7)), so the hub then asks
        // about each waiting recruit: `1` accepts it. If the away ends
        // inside a run, the same lines finish that run by hand. Extra lines
        // are answered "no choice is pending"; the blank lines close a summary.
        "1\n".repeat(24)
    );
    // Seed 5 (below): no choice the lines answer has a greyed first option (a vendor whose first item greys
    // out once bought, or issue #17's Refreshment Table with no mage), where "1" then answers
    // nothing, and the load finds no choice waiting; issue #17's entrance events sent seed 4 to one,
    // and issue #33's auto-equip off sent seed 19's away into a run still going. Seed 5 since issue
    // #68 I68.5: seed 2's away now ends inside a run the lines do not finish.
    let text = play(&["--seed", "5", "--instant"], &input);
    has(&text, "Thrall [1] founds Thrall's Company");
    has(&text, "choice: pick your hero's starting trait");
    has(&text, "== Ragefire Chasm begins");
    has(&text, "choice: pick a boon");
    has(&text, "choice: what do you do?");
    has(&text, "** Ragefire Chasm cleared! **");
    has(&text, "== run over: Ragefire Chasm cleared");
    has(&text, "choice: invite one of the party to the guild");
    has(&text, "joins the guild");
    has(&text, "hub> status");
    has(&text, "roster 2/5");
    has(&text, "guild bank,");
    has(&text, &format!("saved {save}"));
    has(&text, "== while you were away (8h 00m)");
    // [GUILD-024] The away clears far more runs than the queue holds: the
    // report says how many really wait, not how many were ever queued.
    has(&text, "   10 recruit(s) waiting (");
    has(&text, " queued; the queue keeps the latest 10)");
    // Nothing was decided by the policy while auto-pick was off and the
    // player was at the keyboard (the 8 h away forces auto-pick, [SIM-060]).
    let online = &text[..text.find("while you were away").unwrap()];
    assert!(!online.contains("auto-pick chose"), "{online}");
    let taken = text
        .lines()
        .find(|l| l.starts_with("[1] takes off "))
        .unwrap_or_else(|| panic!("no unequip line in:\n{text}"));
    let id = taken
        .rsplit_once(" [")
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(id, _)| id)
        .unwrap();

    // [SAVE-060] a fresh load (seconds after the save) has nothing to catch
    // up; the unequipped item is in the hero's own bags and goes back on.
    let text = play(
        &["--load", save, "--instant"],
        &format!("hero 1\nequip {id} 1\nhero 1\nquit\n"),
    );
    has(&text, &format!("loaded {save}"));
    assert!(!text.contains("while you were away"), "{text}");
    // The first `hero 1`, before the equip: the item is in its inventory,
    // among the run's loot.
    let before = &text[..text.find(&format!("equip {id} 1")).unwrap_or(text.len())];
    let bags = &before[before.find("  inventory:\n").expect("an inventory section")..];
    has(bags, &format!("    [{id}] "));
    // The equip line names the item it put on, as the unequip line did.
    let name = taken
        .strip_prefix("[1] takes off ")
        .and_then(|rest| rest.rsplit_once(" ["))
        .map(|(name, _)| name)
        .unwrap();
    has(&text, &format!("[1] equips {name} [{id}] (main_hand)"));
    has(&text, &format!("[{id}] (main_hand)"));
}

// [SIM-040] with auto-pick on the run plays to its summary without a
// prompt; seed 3 wipes (the first that does since issue #68 I68.5's pools, as golden rfc_seed3;
// 10 did from I68.4's learned abilities, 3 from issue #42's role fill, 593 from task 5.2.3's kits, 87 from
// task 2.3.2), which the summary reports,
// and `pause on` stops after each won fight.
#[test]
fn auto_pick_run_wipes_and_pause_stops_after_fights() {
    let text = play(
        &["--seed", "3", "--instant"],
        "auto on\ncreate Hero orc warrior protection\nstart\n\nheroes\nquit\n",
    );
    has(&text, "auto-pick on");
    has(&text, "(auto-pick chose option");
    has(&text, "== run over: Ragefire Chasm wiped at ");
    has(&text, "(run over: enter to return to the guild hall)");
    has(&text, "hub> heroes");

    let text = play(
        &["--seed", "7", "--instant"],
        "auto on\npause on\ncreate Hero orc warrior protection\nstart\n\nabandon\n\nquit\n",
    );
    let paused = text.matches("paused> ").count();
    assert_eq!(paused, 2, "{text}");
    // Every pause says how to go on, not only the first.
    let hints = text.matches("(paused: enter to go on").count();
    assert_eq!(hints, paused, "{text}");
    has(&text, "== run over: Ragefire Chasm abandoned");
}

// Done (1.7.5) [SIM-050] [PROG-012] spec 02 §4.12: with auto-pick on a
// choice is shown from its `ChoiceRequested` event, and a run-end talent
// pick names whose pick it is and the tier from the choice's context.
#[test]
fn auto_pick_shows_whose_talent_pick_it_is() {
    let text = play(
        &["--seed", "7", "--instant"],
        "auto on\ncreate Hero orc warrior protection\nlog quiet\nstart\n\nquit\n",
    );
    has(
        &text,
        "asked: pick a talent for Hero [1] (tier 10)\n  (auto-pick chose option",
    );
    has(&text, "asked: invite one of the party to the guild\n");
}

// [SIM-003] a rejected command says why and changes nothing; bad input
// is reported, not fatal.
#[test]
fn rejected_and_unknown_commands_are_reported() {
    let mut child_input = String::from("start\nfrobnicate\n");
    child_input += "create Thrall orc warrior protection\n1\nsell 99\nquit\n";
    let mut child = Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .current_dir(root())
        .args(["play", "--seed", "1", "--instant"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(child_input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    has(&text, "rejected: StartRun is not valid in phase NoGuild");
    has(&text, "unknown command `frobnicate`");
    has(
        &text,
        "rejected: item ItemInstanceId(99) is not held in a hero's bags",
    );
    has(&text, "bye");
}

fn prompt_after<'a>(text: &'a str, marker: &str) -> &'a str {
    let rest = &text[text
        .find(marker)
        .unwrap_or_else(|| panic!("no `{marker}` in:\n{text}"))..];
    let end = rest.find("> ").unwrap_or(rest.len());
    let start = rest[..end].rfind('\n').map_or(0, |i| i + 1);
    &rest[start..end]
}

// [SAVE-020] spec 11 §3.3: with a save file named, `play` saves on quit
// and at the end of input, after every accepted command (hub changes, run
// start), at run end and after offline time, not only on the in-run
// interval; nothing typed since the last `save` is lost.
#[test]
fn quit_and_end_of_input_keep_hub_progress() {
    let save = tmp("play_autosave.json");
    let _ = std::fs::remove_file(&save);
    let save = save.to_str().unwrap();
    let text = play(
        &["--seed", "7", "--instant", "--save", save],
        "auto on\ncreate Hero orc warrior protection\nstart\n\nrename Iron Wake\nquit\n",
    );
    has(&text, "the guild is now Iron Wake");
    let text = play(
        &["--load", save, "--instant"],
        "status\nrename Second Wind\n",
    );
    assert_eq!(
        prompt_after(&text, &format!("loaded {save}")),
        "hub",
        "{text}"
    );
    has(&text, "Iron Wake (Horde)");
    // The session above ended at end of input, without `quit`.
    let text = play(&["--load", save, "--instant"], "status\nquit\n");
    has(&text, "Second Wind (Horde)");
}

// [SIM-040] with auto-pick on, a queued recruit raised in the hub is
// answered by the policy at once; the player is not shown a choice that
// any next line would let the policy answer anyway.
#[test]
fn auto_pick_answers_queued_recruits_in_the_hub() {
    let text = play(
        &["--seed", "7", "--instant"],
        "auto on\ncreate Hero orc warrior protection\nstart\n\naway 1h\n\nheroes\nquit\n",
    );
    has(&text, "recruit(s) waiting");
    has(&text, "left the queue");
    assert!(!text.contains("choice: a recruit waits"), "{text}");
    assert!(!text.contains("choice> "), "{text}");
}

// [SIM-042] [GUILD-054] Spec 10 Offline report row: back from time away with
// auto-pick off, the queued recruits wait without a prompt (issue #65), and
// with the queue already full a short away says how many it queued, even
// though no more than the queue holds were queued this time.
#[test]
fn away_with_a_full_queue_says_how_many_it_queued() {
    let text = play(
        &["--seed", "61", "--instant"],
        "auto on\ncreate Hero orc warrior protection\nstart\nauto off\n\naway 2h\nabandon\n\n\naway 15m\nquit\n",
    );
    let second = text.find("while you were away (15:00)").unwrap();
    assert!(!text.contains("choice: a recruit waits"), "{text}");
    let report = text[second..]
        .lines()
        .find(|l| l.contains("recruit(s) waiting"));
    let report = report.unwrap_or_else(|| panic!("no waiting line in:\n{text}"));
    assert!(report.starts_with("   10 recruit(s) waiting ("), "{report}");
    assert!(
        report.ends_with(" queued; the queue keeps the latest 10)"),
        "{report}"
    );
}

// Real-time pacing is `TICKS_PER_SEC` x the speed setting for every tick,
// including ticks that produce no event (spec 01 change log, 1.9.2).
#[test]
fn real_time_pacing_counts_every_tick() {
    use std::io::Read;
    use std::time::{Duration, Instant};
    let mut child = Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .current_dir(root())
        .args(["play", "--seed", "7"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(
            b"auto on\nspeed 4\nlog quiet\ncreate Hero orc warrior protection\nstatus\nstart\n",
        )
        .unwrap();
    stdin.flush().unwrap();
    let t0 = Instant::now();
    // Long enough to cross the walks and quiet ticks of the first fights.
    std::thread::sleep(Duration::from_secs(10));
    stdin.write_all(b"status\n").unwrap();
    stdin.flush().unwrap();
    let elapsed = t0.elapsed();
    stdin.write_all(b"abandon\n\nquit\n").unwrap();
    drop(stdin);
    let mut text = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert!(child.wait().unwrap().success());
    let ticks: Vec<u64> = text
        .lines()
        .filter_map(|l| {
            l.rsplit_once(", tick ")
                .map(|(_, t)| t.trim().parse().unwrap())
        })
        .collect();
    assert_eq!(ticks.len(), 2, "{text}");
    // 4x speed: 40 ticks a second at most (sleeping can only make it slower).
    let allowed = u64::try_from(elapsed.as_millis()).unwrap() / 25 + 3;
    let played = ticks[1] - ticks[0];
    assert!(
        played <= allowed,
        "{played} ticks in {elapsed:?}, at most {allowed}"
    );
}

// [ARCH-050] [PROG-060] [PROG-061] (review of 1.5.7) `dungeons` shows what
// `StartRun` accepts: a `dungeon_clear` modifier is marked locked until a
// first clear unlocks it, and each dungeon its clear count. RFC's first
// clear unlocks Bolstering.
#[test]
fn dungeons_marks_locked_modifiers_and_clears() {
    let mut input = String::from("create Thrall orc warrior protection\n1\nlog quiet\ndungeons\n");
    input += "start rfc\n";
    input += &"1\n".repeat(40);
    input += "\ndungeons\nquit\n";
    // Seed 19: every choice's first option is open (a vendor's first item greys out once bought, and
    // issue #17's Refreshment Table greys its first option with no mage; "1" then answers nothing)
    // and RFC clears. Issue #17's entrance events sent seed 4 to one.
    let text = play(&["--seed", "19", "--instant"], &input);
    let (before, after) = text.split_once("== Ragefire Chasm begins").unwrap();
    has(
        before,
        "modifier: Bolstering (mod=modifier:bolstering) (locked)",
    );
    has(before, "modifier: Fortified (mod=modifier:fortified)\n");
    assert!(!before.contains("cleared 1×"), "{before}");
    has(after, "modifier: Bolstering (mod=modifier:bolstering)\n");
    has(
        after,
        "Ragefire Chasm (dungeon:ragefire_chasm), levels 13–18, cleared 1×",
    );
}

fn last_seen(path: &Path) -> i64 {
    let save: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    save["last_seen_unix"].as_i64().unwrap()
}

// [SAVE-061] Every successful save moves `last_seen_unix` on to now, also when
// the session began from an old save.
#[test]
fn a_save_moves_last_seen_on() {
    let path = tmp("play_last_seen.json");
    let name = path.to_str().unwrap();
    play(
        &["--seed", "1", "--instant", "--save", name],
        "create Thrall orc warrior protection\n1\nquit\n",
    );
    let first = last_seen(&path);
    assert!(first > 1_600_000_000, "{first}");

    // Back a minute, so loading has a little to catch up on. `created_unix` goes
    // back too, so a writer that kept any old time would show below `first`.
    let mut save: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    save["last_seen_unix"] = serde_json::json!(first - 60);
    save["created_unix"] = serde_json::json!(first - 60);
    std::fs::write(&path, serde_json::to_vec(&save).unwrap()).unwrap();
    assert_eq!(last_seen(&path), first - 60);

    play(
        &["--instant", "--load", name, "--save", name],
        "save\nquit\n",
    );
    assert!(last_seen(&path) >= first, "{}", last_seen(&path));
}

// [SAVE-012] A native write goes to `<file>.tmp` and is renamed over the save: none
// is left behind, and a write that cannot make the temp file leaves the old save
// whole, which a direct write to the save would not.
#[test]
fn a_save_is_written_to_a_temp_file_and_renamed() {
    let path = tmp("play_atomic.json");
    let name = path.to_str().unwrap();
    let temp = tmp("play_atomic.json.tmp");
    let _ = std::fs::remove_dir(&temp);
    play(
        &["--seed", "1", "--instant", "--save", name],
        "create Thrall orc warrior protection\n1\nquit\n",
    );
    assert!(!temp.exists(), "the temp file is renamed away");
    let before = std::fs::read(&path).unwrap();

    std::fs::create_dir(&temp).unwrap(); // Nothing can write this path.
    let mut child = Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .current_dir(root())
        .args(["play", "--instant", "--load", name, "--save", name])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"save\nquit\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    std::fs::remove_dir(&temp).unwrap();
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(said.contains("play_atomic.json.tmp"), "{said}");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "the old save is whole"
    );
}

// [GUILD-054] [ARCH-050] Issue #65: recruits queued while away wait in the
// hub with no prompt; `start` runs a dungeon with them queued, `status` lists
// each with its id, and `recruit [id]` / `reject [id]` answer any of them.
#[test]
fn queued_recruits_never_block_and_are_answered_by_id() {
    let away =
        "auto on\ncreate Hero orc warrior protection\nstart\nauto off\n\naway 2h\nabandon\n\n\n";
    let first = play(
        &["--seed", "61", "--instant"],
        &format!("{away}status\nquit\n"),
    );
    let ids: Vec<String> = first
        .lines()
        .skip_while(|l| !l.contains("recruit(s) queued (recruit H"))
        .skip(1)
        .take_while(|l| l.starts_with("  ["))
        .map(|l| l.trim_start()[1..].split(']').next().unwrap().to_owned())
        .collect();
    assert!(ids.len() >= 2, "{first}");
    let script = format!(
        "{away}start\n\nabandon\n\nstatus\nrecruit [{}]\nreject [{}]\nstatus\nquit\n",
        ids[0], ids[1]
    );
    let text = play(&["--seed", "61", "--instant"], &script);
    assert!(!text.contains("choice: a recruit waits"), "{text}");
    assert!(!text.contains("rejected:"), "{text}");
    let after_start = &text[text.rfind("while you were away").unwrap()..];
    has(after_start, "fight: ");
    has(
        after_start,
        &format!(" [{}] left the queue (Rejected)", ids[1]),
    );
    let last_status = &text[text.rfind("recruit(s) queued").unwrap()..];
    assert!(
        !last_status.contains(&format!("  [{}] ", ids[0])),
        "{last_status}"
    );
    assert!(
        !last_status.contains(&format!("  [{}] ", ids[1])),
        "{last_status}"
    );
    has(&text, &format!("[{}] joins the guild", ids[0]));
}
