//! A list of steps that drives the app as a player would, for `just smoke` and later tests
//! (spec 10 §8, `[PRES-110]`): it sends the same [`Intent`]s as a screen, so it reaches the sim only
//! through commands. `scripts/*.json` holds the built-in ones; `--script FILE` reads another.

use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput, NativeKeyCode};
use bevy::input_focus::InputFocus;
use bevy::prelude::*;
use idle_content::common::ChoiceKind;
use idle_sim::Command;
use idle_sim::state::ChoiceId;
use serde::Deserialize;
use thiserror::Error;

use crate::choice_ui::{ChoiceAnswer, ChoiceScreen, screen_of};
use crate::config::RendererChoice;
use crate::diagnostics::{Diagnostics, ToggleDiagnostics};
use crate::loot_rolls::{LootPick, LootResultsContinue};
use crate::menu::{MenuButton, MenuPicked};
use crate::page::{say, say_err};
use crate::player::ticker::Ticker;
use crate::player::{Coverage, Dispatch, Player};
use crate::render::ActiveRenderer;
use crate::saves::SaveSlot;
use crate::saves::prefs::Prefs;
use crate::screens::{CommandFailures, Intent};
use crate::session::Session;
use crate::states::{AppState, RunState, Stage, StateTrace};
use crate::summary::SummaryContinue;
use crate::transfer::SaveButton;
use crate::ui::Toast;
use crate::ui::{Activated, Disabled, TextField, TextValue, UiButton, UiEvent};

/// `scripts/smoke.json`: through every state but `FatalError`.
pub const SMOKE: &str = include_str!("../scripts/smoke.json");
/// `scripts/fatal.json`: into `FatalError`, for a run with no content.
pub const FATAL: &str = include_str!("../scripts/fatal.json");
/// `scripts/check.json`: each dungeon in turn, at 4x in real time, for `--check` on a real renderer
/// (task 4.4.1). Since issue #42 it farms as a player does: Ragefire Chasm twice and each other
/// dungeon three times, a wipe allowed, as randoms are one tank, one healer and DPS. The Library's,
/// the Armory's, the Cathedral's, Razorfen Downs', Uldaman's, Zul'Farrak's, Maraudon's, the Temple of Atal'Hakkar's, both Blackrock Depths parts', both Blackrock Spire parts', Dire Maul's three wings', Scholomance's and both Stratholme parts' runs (issues #43-#57) take no guild member: five
/// randoms at the dungeon's level, as the hero comes to them well under 33. Each dungeon unlocks the next, so its
/// seed is one with a clear among each dungeon's runs: 43 (issue #44; 76, used from issue #43, wipes
/// its three Armory runs on Herod; 90 wipes in Razorfen Kraul; 25 wipes its Library runs). Since
/// issue #45 seed 43 also clears the Cathedral, on the second of its three runs; of seeds 3, 4, 6, 7,
/// 12 and 90 none gets past an earlier dungeon. Razorfen Downs, the script's last, gets eleven runs (issue
/// #46 I46.6): seed 43 wipes the first ten (five randoms at its floor of 34 clear about a third of
/// runs) and clears the eleventh. Uldaman follows with five runs (issue #47, five randoms at its
/// floor of 35; three until I47.8's tune): seed 43 wipes the first four and clears the fifth. Zul'Farrak
/// follows with three runs (issue #48, five randoms at its floor of 43): seed 43 clears the first.
/// Maraudon follows with three runs (issue #49, five randoms at its floor of 42): seed 43 wipes the
/// first, at the Thessala Hydras, and clears the second (since issue #52: clears the first and third).
/// The Temple of Atal'Hakkar follows with three runs (issue #52, five randoms at its floor of 45):
/// seed 43 clears the first. Blackrock Depths follows (issue #53), three runs of the Detention Block
/// (five randoms at its floor of 48), then three of the Upper City (its floor of 54): seed 43 clears
/// the Detention Block on the first and third (the second wipes at Bael'Gar), and the Upper City on
/// the second (the first wipes at the first Anvilrage Marshal pack, the third at Argelmach).
/// Blackrock Spire follows (issue #54), four runs of Lower Blackrock Spire (five randoms at its floor
/// of 53), then five of Upper Blackrock Spire (its floor of 58): seed 43 clears Lower Blackrock Spire on
/// the fourth (the first three wipe at the Scarshield Warlock, Wyrmthalak and Halycon) and Upper
/// Blackrock Spire on the fifth (the first four wipe in the Stadium, at the Blackhand Elites, at
/// Drakkisath and at the Rage Talon Dragon Guard). Rough-tuned at I54.10; I54.12 balances them.
/// Dire Maul follows (issue #55), twelve runs of East (five randoms at its floor of 54), then three of
/// West and three of North (their floor of 57): seed 43 clears East on the twelfth (the first eleven
/// wipe at the Fel Lashes five times, and twice each at the Wildspawn Rogues, the Warpwood Guardians
/// and the Wildspawn Betrayer), West on the first and second (the third wipes at Illyanna and Ferra)
/// and North on the first and second (the third wipes at Kromcrush). Rough-tuned at I55.4, I55.8 and
/// I55.11; I55.13 balances them. Scholomance follows with three runs (issue #56, five randoms at its
/// floor of 57): seed 43 clears the first and second (the third wipes at the Scholomance Handler).
/// Rough-tuned at I56.6; I56.8 balances it. Stratholme follows (issue #57, five randoms at each
/// part's floor, 55 and 57): three Main Gate runs, which seed 43 clears on the second (the first and third wipe
/// at the Plague Ghouls), then three Service Entrance runs, which it clears on the first (the second
/// and third wipe at Ramstein the Gorger). Rough-tuned at I57.5 and I57.9; I57.11 balances them.
/// Issue #68 I68.4 (learned abilities, +25 % stats on every rarity) moved every run: Upper
/// Blackrock Spire now has twelve runs, and seed 43 clears it on the ninth; the counts above that
/// name a run are from before that change, and every dungeon still clears among its runs.
/// Issue #68 I68.5 (bigger ability pools, new gambit rules) moved them again: Shadowfang Keep has
/// eight runs (seed 43 clears the fourth), Lower Blackrock Spire eight (the fifth) and Upper
/// Blackrock Spire twenty (the fourteenth).
pub const CHECK: &str = include_str!("../scripts/check.json");
/// `scripts/varied.json`: `check`'s farming runs with an Alliance hero, a female gnome mage with no dial
/// at 0, so the bodies, gear and randoms differ from `check`'s Horde party; with it, the browser check
/// that the derived asset list covers what a run draws (task 4.7.3). Seed 45 (issue #42, the one seed
/// in 1-100 that ran it to its end) clears Ragefire Chasm to Blackfathom Deeps and wipes its three
/// Razorfen Kraul runs, which still draw the dungeon's first packs; since issue #43 it then stops on
/// the Library's refused `StartRun`, before its Library and Armory runs (no seed in 1-200 clears Razorfen Kraul, so none reaches it).
pub const VARIED: &str = include_str!("../scripts/varied.json");
/// `scripts/perf.json`: Ragefire Chasm at 1x and again at 4x, in real time, for spec 10 §3.12's
/// measurement (task 4.4.3). With `--check`, its phases read apart by speed.
pub const PERF: &str = include_str!("../scripts/perf.json");
/// `scripts/choices.json`: Ragefire Chasm with auto-pick off, each choice answered by pressing its button
/// on screen (task 4.5.1, `[PRES-051]`). Seed 1 asks a boon, an event, a vendor and the invite (task 5.1.2).
pub const CHOICES: &str = include_str!("../scripts/choices.json");
/// `scripts/save.json`: a new hero into Ragefire Chasm, then it stops on the walk, for a page to be
/// reloaded under it (task 4.6.2's browser check, `[SAVE-011]`).
pub const SAVE: &str = include_str!("../scripts/save.json");
/// `scripts/resume.json`: Continue from the main menu into the run a save left, after `save`.
pub const RESUME: &str = include_str!("../scripts/resume.json");
/// `scripts/offline.json`: Continue from the main menu into the offline report, and Continue again once
/// it is in, for task 4.6.4's browser check of a save last seen hours ago (spec 11 §3.7).
pub const OFFLINE: &str = include_str!("../scripts/offline.json");
/// `scripts/whole.json`: the whole game once (task 4.9.3): a hero made on screen, `check`'s farming runs
/// at 4x, a save to a slot and that slot loaded from the menu, an export copied and imported into another
/// slot and played from there, and 8 h away, into the offline report and on. Real time, for `--check` on a
/// real renderer; `just smoke` runs it on the stub with `--ticks-per-frame`. Seed 43 clears all twenty-four
/// among its runs, Razorfen Downs on the eleventh of its eleven, Uldaman on the fifth of its five,
/// Zul'Farrak on the first of its three, Maraudon on the first of its three, the Temple of
/// Atal'Hakkar on the first of its three, the Detention Block on the first of its three, the Upper
/// City on the second of its three, Lower Blackrock Spire on the fourth of its four and Upper
/// Blackrock Spire on the fifth of its five, Dire Maul: East on the twelfth of its twelve, and West
/// and North each on the first of their three, Scholomance on the first of its three, and
/// Stratholme's Main Gate on the second and Service Entrance on the first of their three (issue #57;
/// since issue #68 I68.4 Upper Blackrock Spire has twelve runs and clears on the ninth; since
/// I68.5 Shadowfang Keep has eight (clears the fourth), Lower Blackrock Spire eight (the fifth) and
/// Upper Blackrock Spire twenty (the fourteenth);
/// as `check`; it cleared all twenty-two from issue #56; it cleared all twenty-one from issue #55; it cleared all eighteen from
/// issue #54; it cleared all sixteen from issue
/// #53; it cleared all fourteen from issue #52;
/// it cleared all thirteen from issue #49;
/// it cleared all twelve from issue #48; it cleared all eleven from issue #47; it cleared all ten from issue #46; 76, from issue #43, wipes its Armory runs; 25, from issue
/// #42, wipes its Library runs; 639, from issue #40, wipes in Blackfathom Deeps).
pub const WHOLE: &str = include_str!("../scripts/whole.json");

/// `scripts/repeat.json`: "Repeat the last run" online (task 5.3.3, `[PRES-112]`): auto-pick on, which turns
/// it on, one Start, then three Ragefire Chasm runs in a row with no press, and a key on the third
/// summary's countdown stops it there. On the stub with `ticks_per_frame`, so a countdown is one frame.
pub const REPEAT: &str = include_str!("../scripts/repeat.json");

/// `scripts/prefs.json`: from the main menu's Settings, the UI scale to 125% and the stub as the
/// renderer, then checks the record says so (task 5.4.2). A restart or reload runs `prefs-check`.
pub const PREFS: &str = include_str!("../scripts/prefs.json");
/// `scripts/prefs-check.json`: the record `prefs` left is the one in use after a restart or a reload.
pub const PREFS_CHECK: &str = include_str!("../scripts/prefs-check.json");
/// `scripts/prefs-reset.json`: a record that cannot be read is the defaults, with a warning toast.
pub const PREFS_RESET: &str = include_str!("../scripts/prefs-reset.json");

/// What a script says to do next.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// Wait until the app is here.
    Await(Stage),
    /// Wait until the app is in any of these.
    AwaitAny(Vec<Stage>),
    /// What a placeholder's button would do.
    NewGame,
    Continue {
        away: bool,
    },
    QuitToMenu,
    /// Away from the hub or a run this long, as a hidden page comes back (`[PRES-004]`).
    Away {
        secs: u64,
    },
    /// Leave the offline report, once its catch-up is done.
    DismissReport,
    /// The offline report's Go to the Guild Hall, once its catch-up is done (`[PRES-124]`).
    LeaveToHall,
    /// What the skip button does.
    Skip,
    /// A sim command.
    Command(Command),
    /// A sim command that must be refused. The script goes on, where any other refusal fails it.
    ExpectRefused(Command),
    /// Wait for a toast saying this to be on screen (`[PRES-111]`).
    ExpectToast(String),
    /// Fail unless each of these has been entered.
    ExpectVisited(Vec<Stage>),
    /// What `F3` does.
    ToggleDiagnostics,
    /// Wait for the diagnostics panel to be open, print its text, and fail unless it says each of
    /// these (spec 10 §3.10).
    ExpectDiagnostics(Vec<String>),
    /// Wait for the timeline to drain, print the coverage counter, and fail unless every event the sim
    /// sent was dispatched and each of these variants was among them (`[PRES-020]`, spec 10 §8).
    ExpectDispatched(Vec<String>),
    /// Wait for the run summary's Continue to be enabled, and press it, as a player would.
    PressContinue,
    /// Wait for one enabled button saying exactly this, and press it. Two that say it fail the script.
    Press(String),
    /// Wait for a save button that no label tells apart, and press it as `Press` does.
    PressSave(SaveKey),
    /// Put the focus on the screen's text field and type this over what it holds, key by key.
    Type(String),
    /// A key goes down, as a player's would (one that no control takes: `Q`). The summary's countdown
    /// stops on it (`[PRES-112]`).
    PressKey,
    /// Wait until some text on screen says this.
    AwaitText(String),
    /// Fail unless a choice of each of these kinds was answered by pressing its button on screen
    /// (`answer_with_ui`, `[PRES-051]`).
    ExpectAnsweredByUi(Vec<ChoiceKind>),
    /// Print the UI scale and the preference record, and fail unless the scale shown and the record's
    /// are `scale` percent and the record's renderer is `renderer` (task 5.4.2's restart and reload
    /// checks).
    ExpectPrefs {
        scale: u16,
        renderer: Option<RendererChoice>,
    },
    /// Stop, successfully.
    Exit,
}

/// A save button whose label repeats on screen: Settings' `Export` and `Save here` on each slot's row,
/// and the main menu's `Load` on each card.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SaveKey {
    /// Settings' `Export` of the game in memory.
    ExportGame,
    /// Settings' `Save here` on manual slot N, from 0 (the menu's "Slot N+1").
    SaveTo(u8),
    /// The main menu's `Load` on manual slot N's card.
    Load(u8),
    /// The main menu's `Load` on the autosave's card.
    LoadAuto,
}

/// A whole script.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    pub steps: Vec<Step>,
    /// The new save's seed, if the command line gave none.
    #[serde(default)]
    pub seed: Option<u64>,
    /// Ticks a frame, in place of real time.
    #[serde(default)]
    pub ticks_per_frame: Option<u32>,
    /// Answer each pending choice with its first enabled option, as they come. Other steps wait
    /// for that, so a script need not know how many a run asks. An option that needs a payload (a
    /// recruit with the roster full, `requires_dismiss`) is passed over, so a long script declines.
    #[serde(default)]
    pub answer_choices: bool,
    /// The same, but by pressing the first enabled option's button on the overlay, the summary or hero
    /// creation, through the UI's own events, once it is on screen. Queued recruits are no choice (issue
    /// #65) and wait on the Recruits tab; `tests/tabs.rs` presses their cards' buttons.
    #[serde(default)]
    pub answer_with_ui: bool,
    /// Give up after this many frames, so a stuck script fails rather than hanging CI.
    pub frame_limit: u32,
}

/// A script that cannot be read.
#[derive(Debug, Error)]
pub enum ScriptError {
    #[error("cannot read script {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("bad script {name}: {source}")]
    Parse {
        name: String,
        source: serde_json::Error,
    },
}

impl Script {
    /// `smoke`, `fatal`, `check`, `perf`, `varied`, `choices`, `save`, `resume`, `offline`, `whole`,
    /// `repeat`, or a path.
    pub fn named(name: &str) -> Result<Self, ScriptError> {
        let text = match name {
            "smoke" => SMOKE.to_owned(),
            "fatal" => FATAL.to_owned(),
            "check" => CHECK.to_owned(),
            "perf" => PERF.to_owned(),
            "varied" => VARIED.to_owned(),
            "choices" => CHOICES.to_owned(),
            "save" => SAVE.to_owned(),
            "resume" => RESUME.to_owned(),
            "offline" => OFFLINE.to_owned(),
            "whole" => WHOLE.to_owned(),
            "repeat" => REPEAT.to_owned(),
            "prefs" => PREFS.to_owned(),
            "prefs-check" => PREFS_CHECK.to_owned(),
            "prefs-reset" => PREFS_RESET.to_owned(),
            path => std::fs::read_to_string(path).map_err(|source| ScriptError::Read {
                path: path.to_owned(),
                source,
            })?,
        };
        serde_json::from_str(&text).map_err(|source| ScriptError::Parse {
            name: name.to_owned(),
            source,
        })
    }
}

/// A script under way.
#[derive(Resource, Debug)]
pub struct ScriptRunner {
    script: Script,
    next: usize,
    frames: u32,
    /// How many refusals the script asked for, which do not fail it.
    refusals_expected: usize,
    /// The choice last answered by its button, so it is pressed once.
    pressed: Option<ChoiceId>,
    /// Frames to wait after a press or typing, so the screen has rebuilt before the next step looks.
    settle: u8,
    /// The kinds answered by a button, in order.
    pub answered_by_ui: Vec<ChoiceKind>,
    /// The loot results' Continue last pressed, so it is pressed once.
    pressed_results: Option<Entity>,
    /// The loot pop-up's Need or Pass last pressed, so each is pressed once (issue #39).
    pressed_loot: Option<Entity>,
    /// How many loot results the script went on from (`[PRES-114]`).
    pub loot_results_seen: u32,
    /// Why it failed, if it has. The app then exits with an error.
    pub failure: Option<String>,
}

impl ScriptRunner {
    pub fn new(script: Script) -> Self {
        Self {
            script,
            next: 0,
            frames: 0,
            refusals_expected: 0,
            pressed: None,
            settle: 0,
            answered_by_ui: Vec::new(),
            pressed_results: None,
            pressed_loot: None,
            loot_results_seen: 0,
            failure: None,
        }
    }

    /// Every step done.
    pub fn finished(&self) -> bool {
        self.next >= self.script.steps.len()
    }

    /// The step waited on, for a failure's message.
    fn at(&self) -> String {
        match self.script.steps.get(self.next) {
            Some(step) => format!("step {} ({step:?})", self.next),
            None => "the end".to_owned(),
        }
    }
}

// One system, so its order is simple: this frame's intents reach the handlers after it.
#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(crate) fn run_script(
    mut runner: ResMut<ScriptRunner>,
    trace: Res<StateTrace>,
    failures: Res<CommandFailures>,
    app_state: Res<State<AppState>>,
    run_state: Option<Res<State<RunState>>>,
    session: Option<Res<Session>>,
    (diagnostics, scale, prefs, renderer): (
        Res<Diagnostics>,
        Res<UiScale>,
        Res<Prefs>,
        Option<Res<ActiveRenderer>>,
    ),
    player: Res<Player>,
    dispatch: Res<Dispatch>,
    ticker: Res<Ticker>,
    toasts: Query<&Children, With<Toast>>,
    texts: Query<&Text>,
    mut toggles: MessageWriter<ToggleDiagnostics>,
    mut intents: MessageWriter<Intent>,
    mut exit: MessageWriter<AppExit>,
    mut ui: UiPresses,
) {
    if runner.finished() || runner.failure.is_some() {
        return;
    }
    runner.frames += 1;
    let failure = if let Some(refused) = failures.0.get(runner.refusals_expected) {
        Some(format!("the sim refused a command: {refused}"))
    } else if runner.frames > runner.script.frame_limit {
        Some(format!(
            "stuck at {} after {} frames, in {:?}",
            runner.at(),
            runner.script.frame_limit,
            app_state.get()
        ))
    } else {
        None
    };
    if let Some(failure) = failure {
        say_err!("script failed: {failure}");
        runner.failure = Some(failure);
        exit.write(AppExit::error());
        return;
    }

    // The loot results hold the timeline until Continue (`[PRES-114]`); the sim is already at what comes
    // next, so this goes before any choice.
    if let Some(button) = ui.loot_continue() {
        if runner.pressed_results != Some(button) {
            runner.pressed_results = Some(button);
            runner.loot_results_seen += 1;
            ui.events.write(UiEvent::Pressed(button));
        }
        return;
    }
    if runner.script.answer_with_ui
        && let Some(choice) = session.as_ref().and_then(|s| s.pending_choice())
        && screen_of(choice.kind) == ChoiceScreen::LootRolls
    {
        // A press on an item's Need (else Pass) locks it, one item a frame (issue #39); the last lock
        // confirms the batch, and the app answers each `LootRoll` of it while the script waits
        // (`[PRES-113]`). The choice counts once, as one answer by the UI.
        if let Some(button) = ui.loot_pick()
            && runner.pressed_loot != Some(button)
        {
            runner.pressed_loot = Some(button);
            if runner.pressed != Some(choice.id) {
                runner.pressed = Some(choice.id);
                runner.answered_by_ui.push(choice.kind);
            }
            ui.events.write(UiEvent::Pressed(button));
        }
        return;
    }
    if runner.script.answer_with_ui
        && let Some(choice) = session.as_ref().and_then(|s| s.pending_choice())
        && matches!(
            screen_of(choice.kind),
            ChoiceScreen::Overlay | ChoiceScreen::Summary | ChoiceScreen::HeroCreation
        )
    {
        // Once the screen shows it; the sim waits for it meanwhile (`[SIM-002]`).
        if runner.pressed != Some(choice.id)
            && let Some(button) = ui.first_answer(choice.id)
        {
            runner.pressed = Some(choice.id);
            runner.answered_by_ui.push(choice.kind);
            ui.events.write(UiEvent::Pressed(button));
        }
        return;
    }
    if (runner.script.answer_choices || runner.script.answer_with_ui)
        && let Some(choice) = session.as_ref().and_then(|s| s.pending_choice())
    {
        // A recruit a full roster needs a Dismiss for is passed over: the script names no one.
        let option = choice
            .options
            .iter()
            .position(|option| option.enabled && !option.facts.requires_dismiss);
        intents.write(Intent::Issue(Command::ResolveChoice {
            choice: choice.id,
            option: option.and_then(|at| u8::try_from(at).ok()).unwrap_or(0),
            payload: None,
        }));
        return;
    }

    if runner.settle > 0 {
        runner.settle -= 1;
        return;
    }
    let run = run_state.map(|state| *state.get());
    while let Some(step) = runner.script.steps.get(runner.next).cloned() {
        let intent = match step {
            Step::Await(stage) => {
                if !stage.is_current(*app_state.get(), run) {
                    return;
                }
                None
            }
            Step::AwaitAny(stages) => {
                if !stages.iter().any(|s| s.is_current(*app_state.get(), run)) {
                    return;
                }
                None
            }
            Step::NewGame => Some(Intent::NewGame),
            Step::Continue { away } => Some(Intent::Continue { away }),
            Step::QuitToMenu => Some(Intent::QuitToMenu),
            Step::Away { secs } => Some(Intent::Away { secs }),
            Step::DismissReport => Some(Intent::DismissReport),
            Step::LeaveToHall => Some(Intent::LeaveToHall),
            Step::Skip => Some(Intent::Skip),
            Step::Command(command) => Some(Intent::Issue(command)),
            Step::ExpectRefused(command) => {
                runner.refusals_expected += 1;
                Some(Intent::Issue(command))
            }
            Step::ExpectToast(wanted) => {
                let shown = toasts
                    .iter()
                    .flatten()
                    .filter_map(|child| texts.get(*child).ok())
                    .any(|text| text.0.contains(&wanted));
                if !shown {
                    return;
                }
                None
            }
            Step::ExpectVisited(stages) => {
                let missing: Vec<_> = stages.iter().filter(|s| !trace.0.contains(s)).collect();
                if !missing.is_empty() {
                    let failure = format!("never entered {missing:?}; entered {:?}", trace.0);
                    say_err!("script failed: {failure}");
                    runner.failure = Some(failure);
                    exit.write(AppExit::error());
                    return;
                }
                None
            }
            Step::ToggleDiagnostics => {
                runner.next += 1;
                toggles.write(ToggleDiagnostics);
                return;
            }
            Step::ExpectDiagnostics(wanted) => {
                if !diagnostics.open || diagnostics.text.is_empty() {
                    return;
                }
                say!("{}", diagnostics.text);
                let text = &diagnostics.text;
                let missing: Vec<_> = wanted.iter().filter(|at| !text.contains(*at)).collect();
                if !missing.is_empty() {
                    let failure = format!("diagnostics do not say {missing:?}:\n{text}");
                    say_err!("script failed: {failure}");
                    runner.failure = Some(failure);
                    exit.write(AppExit::error());
                    return;
                }
                None
            }
            Step::ExpectDispatched(wanted) => {
                if player.0.depth() > 0 || !dispatch.out.is_empty() {
                    return;
                }
                if let Some(failure) = coverage_failure(&dispatch.coverage, &wanted)
                    .or_else(|| ticker.file_error.clone())
                {
                    say_err!("script failed: {failure}");
                    runner.failure = Some(failure);
                    exit.write(AppExit::error());
                    return;
                }
                None
            }
            Step::PressContinue => {
                let Some(button) = ui.continues.iter().next() else {
                    return;
                };
                runner.next += 1;
                ui.events.write(UiEvent::Pressed(button));
                return;
            }
            Step::Press(label) => {
                let mut found = ui.labelled(&label);
                // The menu's Continue is Enter game since issue #59 (`[PRES-133]`); scripts still say
                // Continue, and it does what Continue did.
                if found.is_empty() && label == MENU_CONTINUE {
                    found.extend(
                        ui.menus
                            .iter()
                            .filter(|(_, button)| **button == MenuButton::Continue)
                            .map(|(entity, _)| entity),
                    );
                }
                if found.len() > 1 {
                    let failure = format!("{} enabled buttons say {label:?}", found.len());
                    say_err!("script failed: {failure}");
                    runner.failure = Some(failure);
                    exit.write(AppExit::error());
                    return;
                }
                let Some(button) = found.first().copied() else {
                    return;
                };
                runner.next += 1;
                runner.settle = SETTLE_FRAMES;
                // As a click arrives, so a modal's button answers it (`route`).
                ui.clicks.write(Activated(button));
                return;
            }
            Step::PressSave(key) => {
                let Some((button, last)) = ui.save_button(key) else {
                    return;
                };
                if last {
                    runner.next += 1;
                }
                runner.settle = SETTLE_FRAMES;
                ui.clicks.write(Activated(button));
                return;
            }
            Step::Type(text) => {
                if !ui.type_over(&text) {
                    return;
                }
                runner.next += 1;
                runner.settle = SETTLE_FRAMES;
                return;
            }
            Step::PressKey => {
                runner.next += 1;
                ui.press_key();
                return;
            }
            Step::AwaitText(wanted) => {
                if !texts.iter().any(|text| text.0.contains(&wanted)) {
                    return;
                }
                None
            }
            Step::ExpectAnsweredByUi(kinds) => {
                let answered = &runner.answered_by_ui;
                let missing: Vec<_> = kinds.iter().filter(|k| !answered.contains(k)).collect();
                say!("answered by the UI: {answered:?}");
                say!("loot results shown: {}", runner.loot_results_seen);
                if !missing.is_empty() {
                    let failure = format!("no choice of {missing:?} answered on screen");
                    say_err!("script failed: {failure}");
                    runner.failure = Some(failure);
                    exit.write(AppExit::error());
                    return;
                }
                None
            }
            Step::ExpectPrefs {
                scale: want_scale,
                renderer: want_renderer,
            } => {
                let shown = crate::settings::scale_percent(&scale);
                let running = renderer.as_ref().map_or("none", |r| r.0.name());
                say!(
                    "prefs: UI scale {shown}% (record {}%), renderer {:?}, running {running}",
                    prefs.ui_scale_percent,
                    prefs.renderer
                );
                if shown != want_scale
                    || prefs.ui_scale_percent != want_scale
                    || prefs.renderer != want_renderer
                {
                    let failure = format!(
                        "prefs are {shown}% and {:?}, not {want_scale}% and {want_renderer:?}",
                        prefs.renderer
                    );
                    say_err!("script failed: {failure}");
                    runner.failure = Some(failure);
                    exit.write(AppExit::error());
                    return;
                }
                None
            }
            Step::Exit => {
                exit.write(AppExit::Success);
                None
            }
        };
        runner.next += 1;
        if let Some(intent) = intent {
            // One a frame, so its handler has run before the next step looks.
            intents.write(intent);
            return;
        }
    }
}

/// Frames a press or typing waits for, so that a screen it moved has been rebuilt: the toolkit routes a
/// click the frame it is sent or the next, the screen reads the press then or a frame later, and its new
/// buttons are there the frame after.
const SETTLE_FRAMES: u8 = 3;

/// The label a script presses for the main menu's Enter game, as it was called before issue #59.
const MENU_CONTINUE: &str = "Continue";

/// A button that can be pressed now.
type Pressable = (With<UiButton>, Without<Disabled>);

/// What a script presses on screen, as a mouse or a key would (`[PRES-051]`).
#[derive(SystemParam)]
pub(crate) struct UiPresses<'w, 's> {
    answers: Query<'w, 's, (Entity, &'static ChoiceAnswer), Without<Disabled>>,
    loot:
        Query<'w, 's, (Entity, &'static LootPick, &'static InheritedVisibility), Without<Disabled>>,
    loot_results: Query<'w, 's, Entity, With<LootResultsContinue>>,
    continues: Query<'w, 's, Entity, (With<SummaryContinue>, Without<Disabled>)>,
    buttons: Query<'w, 's, (Entity, &'static Children), Pressable>,
    labels: Query<'w, 's, &'static Text>,
    nested: Query<'w, 's, &'static Children>,
    saves: Query<'w, 's, (Entity, &'static SaveButton), Pressable>,
    menus: Query<'w, 's, (Entity, &'static MenuButton), Pressable>,
    picked: Option<Res<'w, MenuPicked>>,
    fields: Query<'w, 's, (Entity, &'static TextValue), With<TextField>>,
    focus: ResMut<'w, InputFocus>,
    keys: MessageWriter<'w, KeyboardInput>,
    clicks: MessageWriter<'w, Activated>,
    events: MessageWriter<'w, UiEvent>,
}

impl UiPresses<'_, '_> {
    /// The enabled buttons whose label is `label`, in entity order. A button's label is a text child;
    /// with no button labelled so, a text one level further down counts, as a roster row's name sits
    /// in its words column (issue #21 round 2: a script clicks a hero into the party).
    fn labelled(&self, label: &str) -> Vec<Entity> {
        let says = |entity: Entity| self.labels.get(entity).is_ok_and(|text| text.0 == label);
        let mut found: Vec<Entity> = self
            .buttons
            .iter()
            .filter(|(_, children)| children.iter().any(says))
            .map(|(entity, _)| entity)
            .collect();
        if found.is_empty() {
            found = self
                .buttons
                .iter()
                .filter(|(_, children)| {
                    children.iter().any(|child| {
                        self.nested
                            .get(child)
                            .is_ok_and(|grand| grand.iter().any(says))
                    })
                })
                .map(|(entity, _)| entity)
                .collect();
        }
        found.sort();
        found
    }

    /// The enabled button `key` names, if it is on screen, and whether pressing it finishes the step. A
    /// load is two presses (`[PRES-133]`): the slot's row to pick it, then Enter game once it is picked.
    fn save_button(&self, key: SaveKey) -> Option<(Entity, bool)> {
        let (save, slot) = match key {
            SaveKey::ExportGame => (Some(SaveButton::ExportGame), None),
            SaveKey::SaveTo(n) => (Some(SaveButton::SaveTo(n)), None),
            SaveKey::Load(n) => (None, Some(SaveSlot::Manual(n))),
            SaveKey::LoadAuto => (None, Some(SaveSlot::Auto)),
        };
        let menu = |wanted: MenuButton| {
            self.menus
                .iter()
                .find(|(_, button)| **button == wanted)
                .map(|(entity, _)| entity)
        };
        match (save, slot) {
            (Some(save), _) => self
                .saves
                .iter()
                .find(|(_, button)| **button == save)
                .map(|(entity, _)| (entity, true)),
            (None, Some(slot)) => {
                let row = menu(MenuButton::Select(slot))?;
                if self.picked.as_ref().is_some_and(|p| p.0 == Some(slot)) {
                    menu(MenuButton::Continue).map(|enter| (enter, true))
                } else {
                    Some((row, false))
                }
            }
            (None, None) => None,
        }
    }

    /// Focuses the one text field and sends the keys that replace its text with `text`: a `Backspace`
    /// for each character there, then each character. `false` while no field is on screen.
    fn type_over(&mut self, text: &str) -> bool {
        let Some((field, held)) = self
            .fields
            .iter()
            .next()
            .map(|(entity, value)| (entity, value.0.chars().count()))
        else {
            return false;
        };
        self.focus.0 = Some(field);
        // No window: the field takes keys from any.
        let key = |logical_key: Key, text: Option<&str>| KeyboardInput {
            key_code: KeyCode::Unidentified(NativeKeyCode::Unidentified),
            logical_key,
            state: ButtonState::Pressed,
            text: text.map(Into::into),
            repeat: false,
            window: Entity::PLACEHOLDER,
        };
        for _ in 0..held {
            self.keys.write(key(Key::Backspace, None));
        }
        for c in text.chars() {
            let typed = c.to_string();
            self.keys.write(key(
                Key::Character(typed.as_str().into()),
                Some(typed.as_str()),
            ));
        }
        true
    }

    /// `Q` goes down, from no window, as [`type_over`](Self::type_over)'s keys do.
    fn press_key(&mut self) {
        self.keys.write(KeyboardInput {
            key_code: KeyCode::KeyQ,
            logical_key: Key::Character("q".into()),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    /// The loot results' Continue, if they are on screen.
    fn loot_continue(&self) -> Option<Entity> {
        self.loot_results.iter().next()
    }

    /// A shown, unlocked item's Need in the loot pop-up, else its Pass (Need is disabled where no guild
    /// hero may roll), if the pop-up is on screen: the answer "Roll!" sent before issue #39.
    fn loot_pick(&self) -> Option<Entity> {
        let (_, first, _) = self.loot.iter().find(|(_, _, shown)| shown.get())?;
        self.loot
            .iter()
            .filter(|(_, pick, shown)| pick.item == first.item && shown.get())
            .min_by_key(|(_, pick, _)| pick.choice.option())
            .map(|(entity, ..)| entity)
    }

    /// The enabled button of `choice`'s lowest option, if it is on screen.
    fn first_answer(&self, choice: ChoiceId) -> Option<Entity> {
        self.answers
            .iter()
            .filter_map(|(entity, answer)| {
                answer
                    .option()
                    .filter(|(of, _)| *of == choice)
                    .map(|(_, option)| (option, entity))
            })
            .min()
            .map(|(_, entity)| entity)
    }
}

/// Prints the counter, and says what is wrong with it if anything is.
fn coverage_failure(coverage: &Coverage, wanted: &[String]) -> Option<String> {
    say!("event coverage: variant, seen, dispatched");
    for (name, seen, dispatched) in coverage.rows() {
        say!("  {name:<20} {seen:>6} {dispatched:>6}");
    }
    let lost = coverage.lost();
    if !lost.is_empty() {
        return Some(format!("events the sim sent went undispatched: {lost:?}"));
    }
    let names: Vec<_> = coverage.rows().map(|(name, ..)| name).collect();
    let missing: Vec<_> = wanted
        .iter()
        .filter(|name| !names.contains(&name.as_str()))
        .collect();
    (!missing.is_empty()).then(|| format!("no event of {missing:?} in {names:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // [PRES-110] The built-in scripts parse, and a typo in one is an error, not a skipped step.
    #[test]
    fn the_built_in_scripts_parse() {
        assert!(Script::named("smoke").is_ok());
        assert!(Script::named("fatal").is_ok());
        assert!(Script::named("check").is_ok());
        assert!(Script::named("perf").is_ok());
        assert!(Script::named("varied").is_ok());
        assert!(Script::named("choices").is_ok());
        assert!(Script::named("save").is_ok());
        assert!(Script::named("resume").is_ok());
        assert!(Script::named("offline").is_ok());
        assert!(Script::named("whole").is_ok_and(|s| s.ticks_per_frame.is_none()));
        assert!(Script::named("repeat").is_ok());
        for name in ["prefs", "prefs-check", "prefs-reset"] {
            assert!(Script::named(name).is_ok(), "{name}");
        }
        let typo = r#"{ "steps": [{ "awiat": "hub" }], "frame_limit": 1 }"#;
        assert!(serde_json::from_str::<Script>(typo).is_err());
    }
}
