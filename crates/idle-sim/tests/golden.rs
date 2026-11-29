//! Golden replays (spec 03 §9, spec 12 §3.4). Tags: SIM-070, TEST-030,
//! TEST-031, TEST-032.
//!
//! Every golden in [`GOLDENS`] (`tests/golden/*.json`) is replayed against `content/base`: a
//! mismatch fails, a golden recorded against other content is reported
//! stale and skipped. `just golden` runs this file; `just test-wasm` runs
//! it as wasm too. Regenerate with `just golden-update <name>|--all` and
//! say why in the commit (`[SIM-070]`).

use std::sync::Arc;

use idle_content::ContentDb;
use idle_sim::EventKind;
use idle_sim::events::ResolvedBy;
use idle_sim::replay::{self, Script, Status};

fn content() -> Arc<ContentDb> {
    let root = env!("CARGO_MANIFEST_DIR");
    Arc::new(
        idle_content::load_dir(format!("{root}/../../content/base")).expect("content/base loads"),
    )
}

/// Every golden, by file name. The lint fence bans file system calls in
/// this crate's tests too, so the files are compiled in: a new golden
/// gets a row here. The `[TEST-032]` v1 set: a clear and a wipe per v1
/// dungeon (WC and DM after the RFC, and WC, clears that unlock them),
/// one offline catch-up, one invite accepted by the player, one hub-only
/// script, one auto-pick-off pause. Recorded with `idle-headless run`
/// (`--dungeon` repeated, `--offline`, `--choices first|wait`); the
/// hub-only one by hand, its `expect` by `idle-headless replay --update`.
const GOLDENS: &[(&str, &str)] = &[
    ("rfc_seed1", include_str!("golden/rfc_seed1.json")),
    ("rfc_seed6", include_str!("golden/rfc_seed6.json")),
    ("rfc_seed3", include_str!("golden/rfc_seed3.json")),
    // RFC clear, then WC.
    ("wc_seed1", include_str!("golden/wc_seed1.json")),
    ("wc_seed3", include_str!("golden/wc_seed3.json")),
    // RFC and WC clears, then DM.
    ("dm_seed8", include_str!("golden/dm_seed8.json")),
    ("dm_seed2", include_str!("golden/dm_seed2.json")),
    // RFC, WC and DM clears, then Shadowfang Keep (spec 14 `[DGN-005]`).
    ("sfk_seed14", include_str!("golden/sfk_seed14.json")),
    ("sfk_seed1", include_str!("golden/sfk_seed1.json")),
    // RFC, WC, DM and SFK clears, then Blackfathom Deeps (spec 14 `[DGN-005]`).
    ("bfd_seed106", include_str!("golden/bfd_seed106.json")),
    ("bfd_seed49", include_str!("golden/bfd_seed49.json")),
    // RFC, WC, DM, SFK and BFD clears, then Razorfen Kraul (spec 14 `[DGN-005]`).
    ("rfk_seed1", include_str!("golden/rfk_seed1.json")),
    ("rfk_seed141", include_str!("golden/rfk_seed141.json")),
    // The six dungeons cleared, then the Scarlet Monastery Library (spec 14 `[DGN-005]`).
    ("sml_seed1958", include_str!("golden/sml_seed1958.json")),
    // The same ladder, the Library run with no guild member: five level-33 randoms.
    (
        "sml_seed106_party33",
        include_str!("golden/sml_seed106_party33.json"),
    ),
    // The six dungeons cleared, then the Library and the Scarlet Monastery Armory
    // with no guild member (spec 14 `[DGN-005]`): randoms at each dungeon's floor,
    // the Library retried until it clears (up to three runs), then one Armory run.
    ("sma_seed1958", include_str!("golden/sma_seed1958.json")),
    // The same on the seed-106 ladder, the Armory run wiping (five level-35 randoms).
    (
        "sma_seed106_party35",
        include_str!("golden/sma_seed106_party35.json"),
    ),
    // `sma_seed1958`'s ladder, then the Scarlet Monastery Cathedral with no guild
    // member: level-34 randoms, retried until a run clears (the ninth, after I45.7's tune).
    ("smc_seed1958", include_str!("golden/smc_seed1958.json")),
    // The same ladder's first Cathedral run, which wipes (five level-34 randoms).
    (
        "smc_seed1958_party34",
        include_str!("golden/smc_seed1958_party34.json"),
    ),
    // `smc_seed1958` to its Cathedral clear, then Razorfen Downs with no guild member:
    // level-34 randoms, retried until a run clears (the fourth, issue #46 I46.4).
    ("rfd_seed1958", include_str!("golden/rfd_seed1958.json")),
    // The same ladder's first Razorfen Downs run, which wipes (five level-34 randoms).
    (
        "rfd_seed1958_party34",
        include_str!("golden/rfd_seed1958_party34.json"),
    ),
    // `rfd_seed1958` to its Razorfen Downs clear, then Uldaman with no guild member:
    // level-35 randoms, retried until a run clears (the fourth, issue #47 I47.6).
    ("uld_seed1958", include_str!("golden/uld_seed1958.json")),
    // The same ladder's first Uldaman run, which wipes (five level-35 randoms).
    (
        "uld_seed1958_party35",
        include_str!("golden/uld_seed1958_party35.json"),
    ),
    // `uld_seed1958` to its Uldaman clear, then Zul'Farrak with no guild member:
    // level-43 randoms, retried until a run clears (the fourth, issue #48 I48.4).
    ("zf_seed1958", include_str!("golden/zf_seed1958.json")),
    // The same ladder's first Zul'Farrak run, which wipes (five level-43 randoms).
    (
        "zf_seed1958_party43",
        include_str!("golden/zf_seed1958_party43.json"),
    ),
    // `zf_seed1958` to its Zul'Farrak clear, then Maraudon with no guild member:
    // level-42 randoms, retried until a run clears (the fourth; issue #49 I49.7, I49.9).
    ("mar_seed1958", include_str!("golden/mar_seed1958.json")),
    // The same ladder's first Maraudon run, which wipes on Theradras.
    (
        "mar_seed1958_party42",
        include_str!("golden/mar_seed1958_party42.json"),
    ),
    // `mar_seed1958` to its Maraudon clear, then the Temple of Atal'Hakkar with no guild
    // member: level-45 randoms, retried until a run clears (the second; issue #52 I52.6).
    ("st_seed1958", include_str!("golden/st_seed1958.json")),
    // The same ladder's first temple run, which wipes on a pack of Unliving Atal'ai.
    (
        "st_seed1958_party45",
        include_str!("golden/st_seed1958_party45.json"),
    ),
    // `st_seed1958` to its temple clear, then Blackrock Depths: Detention Block with no
    // guild member: level-48 randoms, whose first run clears (issue #53 I53.9).
    ("brdd_seed1958", include_str!("golden/brdd_seed1958.json")),
    // The same ladder's second Detention Block run, which wipes on a pack of Anvilrage
    // Footmen and an Officer.
    (
        "brdd_seed1958_party48",
        include_str!("golden/brdd_seed1958_party48.json"),
    ),
    // `brdd_seed1958` to its Detention Block clear, then Blackrock Depths: Upper City with no
    // guild member: level-54 randoms, whose fifth run clears (issue #53 I53.12).
    ("brdu_seed1958", include_str!("golden/brdu_seed1958.json")),
    // The same ladder's first Upper City run, which wipes on Golem Lord Argelmach.
    (
        "brdu_seed1958_party54",
        include_str!("golden/brdu_seed1958_party54.json"),
    ),
    // `brdu_seed1958` to its Upper City clear, then Lower Blackrock Spire with no guild member:
    // level-53 randoms, whose fifth run clears (issue #54 I54.6).
    ("lbrs_seed1958", include_str!("golden/lbrs_seed1958.json")),
    // The same ladder's first Lower Blackrock Spire run, which wipes on a pack of Scarshield
    // Spellbinders.
    (
        "lbrs_seed1958_party53",
        include_str!("golden/lbrs_seed1958_party53.json"),
    ),
    // `lbrs_seed1958` to its Lower Blackrock Spire clear, then Upper Blackrock Spire with no
    // guild member: level-58 randoms, whose sixth run clears (issue #54 I54.10).
    ("ubrs_seed1958", include_str!("golden/ubrs_seed1958.json")),
    // The same ladder's first Upper Blackrock Spire run, which wipes on a pack of Blackhand
    // Iron Guards.
    (
        "ubrs_seed1958_party58",
        include_str!("golden/ubrs_seed1958_party58.json"),
    ),
    ("dme_seed1958", include_str!("golden/dme_seed1958.json")),
    (
        "dme_seed1958_party54",
        include_str!("golden/dme_seed1958_party54.json"),
    ),
    ("dmw_seed1958", include_str!("golden/dmw_seed1958.json")),
    (
        "dmw_seed1958_party57",
        include_str!("golden/dmw_seed1958_party57.json"),
    ),
    ("dmn_seed1958", include_str!("golden/dmn_seed1958.json")),
    (
        "dmn_seed1958_party57",
        include_str!("golden/dmn_seed1958_party57.json"),
    ),
    (
        "scholo_seed1958",
        include_str!("golden/scholo_seed1958.json"),
    ),
    (
        "scholo_seed1958_party57",
        include_str!("golden/scholo_seed1958_party57.json"),
    ),
    (
        "stratmg_seed1958",
        include_str!("golden/stratmg_seed1958.json"),
    ),
    (
        "stratmg_seed1958_party55",
        include_str!("golden/stratmg_seed1958_party55.json"),
    ),
    (
        "stratse_seed1958",
        include_str!("golden/stratse_seed1958.json"),
    ),
    (
        "stratse_seed1958_party57",
        include_str!("golden/stratse_seed1958_party57.json"),
    ),
    // An RFC clear, then one hour offline (six more clears since issue #42, each queueing
    // a candidate; nobody joins, ADR-0024 (7)).
    (
        "rfc_offline_seed6",
        include_str!("golden/rfc_offline_seed6.json"),
    ),
    // Auto-pick off; every choice answered by `ResolveChoice`, the
    // run-end invite accepted.
    (
        "rfc_invite_seed1",
        include_str!("golden/rfc_invite_seed1.json"),
    ),
    // Auto-pick off; the game pauses at its first choice for the rest of
    // the 1500 ticks: the entrance event after the preparation fight since
    // issue #17 (the first boon pick before).
    (
        "rfc_pause_seed1",
        include_str!("golden/rfc_pause_seed1.json"),
    ),
    // No run: trait, talent, unequip, equip, unequip, sell.
    ("hub_seed1", include_str!("golden/hub_seed1.json")),
];

/// The expected outcome of each `[TEST-032]` golden, so a re-record that
/// turns a clear into a wipe is caught, and the dungeon its last run is in. Issue #17's entrance events (I17.2)
/// moved the outcomes again, so the pairs are now the first seeds that keep
/// each promise: RFC's wipe `rfc_seed3`, WC's clear `wc_seed2` and wipe
/// `wc_seed5`, DM's clear `dm_seed4` and wipe `dm_seed1`; SFK's clear
/// `sfk_seed2` and wipe `sfk_seed50` (issue #31 I31.9); BFD's clear
/// `bfd_seed9` and wipe `bfd_seed2` (issue #32 I32.4; lost offline runs,
/// rejected commands: `every_golden_exercises_its_promise`). Issue #33 (I33.2,
/// auto-equip off) replaced `wc_seed1`, `dm_seed2`, `sfk_seed4`, `bfd_seed66`
/// and `bfd_seed11`, whose ladders no longer reached their dungeon or outcome.
/// RFK's clear `rfk_seed355` and wipe `rfk_seed9` (issue #40 I40.5): of
/// ladder seeds 1-400, 20 reach RFK and one clears. Issue #42's role fill
/// (randoms are DPS once the party has a tank and a healer) moved the
/// outcomes again; the RFC rows, `wc_seed5` and `dm_seed1` still keep their
/// promise, and the rest are the first ladder seeds that do: WC's clear
/// `wc_seed1`, DM's clear `dm_seed8`, SFK's clear `sfk_seed44` and wipe
/// `sfk_seed8`, BFD's clear `bfd_seed44` and wipe `bfd_seed49`, RFK's clear
/// `rfk_seed106` and wipe `rfk_seed44` (of seeds 1-2000, 27 reach RFK and
/// three clear: 106, 900, 1958). The Library (issue #43 I43.6, damage scale
/// 20000 bp): its clear `sml_seed106` is the first of those three, and its wipe
/// `sml_seed106_party33` is that ladder with the Library run started with no
/// guild member, so five level-33 randoms wipe rather than a level-18 hero.
/// Issue #43 I43.8 cut `xp_to_next` for levels 16-24 by 30 %, and the seed-44
/// ladder no longer clears SFK, so SFK's clear is now `sfk_seed14`, BFD's clear
/// `bfd_seed106` and RFK's wipe `rfk_seed141` (the first ladder seeds that do).
/// The Armory (issue #44 I44.4): no ladder seed of 1-2000 clears the Library
/// with the ladder's level-18 hero, so its goldens send randoms (no guild
/// member) into the Library until it clears, up to three runs, then into the
/// Armory: of the RFK-clearing ladders 106, 900 and 1958, `sma_seed1958` clears
/// the Armory and `sma_seed106_party35` wipes on Herod. Issue #44 I44.6: the
/// Library's clear was `sml_seed106`, whose replay ended partway through its
/// Library run (which wipes), so its `cleared` was the RFK run's; it is now
/// `sml_seed1958`, `sma_seed1958` up to the Armory start, whose third Library
/// run of randoms clears. The Cathedral (issue #45 I45.5): only ladder 1958
/// clears the Armory, so both Cathedral goldens extend `sma_seed1958` with
/// Cathedral runs of level-34 randoms (no guild member): `smc_seed1958_party34`
/// is its first run, which wipes, and `smc_seed1958` retries until a run
/// clears (the ninth since I45.7's tune, at 34 % fresh clears). Razorfen Downs
/// (issue #46 I46.4) extends `smc_seed1958` past its Cathedral clear the same way:
/// `rfd_seed1958_party34` is its first run of level-34 randoms, which wipes, and
/// `rfd_seed1958` retries until a run clears (the fourth, at 33 % fresh clears).
/// Uldaman (issue #47 I47.6) extends `rfd_seed1958` past its Razorfen Downs clear
/// the same way: `uld_seed1958_party35` is its first run of level-35 randoms,
/// which wipes, and `uld_seed1958` retries until a run clears (the fourth, at
/// 28 % fresh clears). Zul'Farrak (issue #48 I48.4) extends `uld_seed1958` past
/// its Uldaman clear the same way: `zf_seed1958_party43` is its first run of
/// level-43 randoms, which wipes, and `zf_seed1958` retries until a run clears
/// (the fourth, at 37 % fresh clears). Maraudon (issue #49 I49.7) extends
/// `zf_seed1958` past its Zul'Farrak clear with runs of level-42 randoms, each
/// started at the previous run's `RunFinished` (a tick later when an invite
/// choice is still open on it). Since I49.9's tune `mar_seed1958_party42` is the
/// first, which wipes on Theradras, and `mar_seed1958` retries until a run
/// clears (the fourth, after wipes on Rotgrip and Noxxion, at 35 % fresh clears).
/// Issue #50 I50.2's boss loot floor (`[PROG-062]`) moved every run's length, so each
/// ladder's `StartRun` was moved to the previous run's `RunFinished` burst; every
/// golden kept its outcome but WC's wipe `wc_seed5`, which now clears: it is
/// `wc_seed2`, the first ladder seed that wipes in WC. The Temple of Atal'Hakkar (issue #52
/// I52.6) extends `mar_seed1958` past its Maraudon clear the same way:
/// `st_seed1958_party45` is its first run of level-45 randoms, which wipes on a pack of
/// Unliving Atal'ai and ends after that run's `RunFinished`, and `st_seed1958` retries
/// until a run clears (the second, at 36 % fresh clears). Blackrock Depths: Detention Block
/// (issue #53 I53.9) extends `st_seed1958` past its temple clear the same way, with
/// level-48 randoms started at the temple clear's `RunFinished` a tick later:
/// `brdd_seed1958` is the first run, which clears (at 35 % fresh clears), and
/// `brdd_seed1958_party48` goes on to the second, which wipes on a pack of Anvilrage
/// Footmen and an Officer and ends after that run's `RunFinished`. Blackrock Depths: Upper
/// City (issue #53 I53.12) extends `brdd_seed1958` past its Detention Block clear the same
/// way, with level-54 randoms: `brdu_seed1958_party54` is the first run, which wipes on Golem
/// Lord Argelmach and ends after that run's `RunFinished`, and `brdu_seed1958` retries until
/// a run clears (the sixth since I53.14's tune, at 31 % fresh clears). Lower Blackrock Spire
/// (issue #54 I54.6) extends `brdu_seed1958` past its Upper City clear the same way, with
/// level-53 randoms: `lbrs_seed1958_party53` is the first run, which wipes on a pack of
/// Scarshield Spellbinders and ends after that run's `RunFinished`, and `lbrs_seed1958` retries
/// until a run clears (the fifth, at 28 % fresh clears). Upper Blackrock Spire (issue #54
/// I54.10) extends `lbrs_seed1958` past its Lower Blackrock Spire clear the same way, with
/// level-58 randoms: `ubrs_seed1958_party58` is the first run, which wipes on a pack of
/// Blackhand Iron Guards and ends after that run's `RunFinished`, and `ubrs_seed1958` retries
/// until a run clears (the sixth, at 29 % fresh clears). Dire Maul: East (issue #55 I55.4)
/// extends `ubrs_seed1958` past its Upper Blackrock Spire clear the same way, with level-54
/// randoms: `dme_seed1958_party54` is the first run, which wipes on a pack of Fel Lashes and
/// ends after that run's `RunFinished`, and `dme_seed1958` retries until a run clears (the
/// fourth, at 33 % fresh clears). Dire Maul: West (issue #55 I55.8) extends `dme_seed1958` past
/// its East clear the same way, with level-57 randoms, each run started the tick after the last
/// one's `RunFinished`: `dmw_seed1958_party57` is the first run, which wipes on Illyanna Ravenoak
/// and Ferra and ends after that run's `RunFinished`, and `dmw_seed1958` retries until a run
/// clears (the second, at 38 % fresh clears). Dire Maul: North (issue #55 I55.11) extends
/// `dmw_seed1958` past its West clear with the same level-57 party, each run started the tick
/// after the last one's `RunFinished`: its first run clears (`dmn_seed1958`), so the wipe golden
/// `dmn_seed1958_party57` plays one more run after that clear, which wipes on a pack of Gordok
/// Mage-Lords, and ends after its `RunFinished`. Scholomance (issue #56 I56.6) extends
/// `dmn_seed1958` past its North clear with the same level-57 party, each run started the tick
/// after the last one's `RunFinished`: `scholo_seed1958_party57` is the first run, which wipes on
/// a pack of Diseased Ghouls and ends after that run's `RunFinished`, and `scholo_seed1958`
/// retries until a run clears (the second, at 27 % fresh clears). Stratholme: Main Gate (issue
/// #57 I57.5) extends `scholo_seed1958` past its Scholomance clear the same way, each run started
/// the tick after the last one's `RunFinished`, the party now level 55:
/// `stratmg_seed1958_party55` is the first run, which wipes on Dathrohan and Balnazzar's node and
/// ends after that run's `RunFinished`, and `stratmg_seed1958` retries until a run clears (the
/// second, at 34 % fresh clears). Stratholme: Service Entrance (issue #57 I57.9) extends
/// `stratmg_seed1958` past its Main Gate clear the same way, the party now level 57:
/// `stratse_seed1958` is the first run, which clears, and `stratse_seed1958_party57` goes on
/// until a run wipes (the third, on Ramstein's node, at 36 % fresh clears) and ends after that
/// run's `RunFinished`.
///
/// Issue #68 I68.4 (heroes cast only their learned abilities, and every rarity gained +25 %
/// stats) moved every run, so every golden was re-picked by one rule: each `StartRun` at the
/// previous run's `RunFinished` (a tick or so later if the command is refused there), a ladder
/// step retried until it clears, and each golden ending the tick after its last run's
/// `RunFinished`. A hero-ladder golden is the prefix of its seed's ladder up to the first run in
/// its dungeon with its outcome; where its seed has none, the first seed that has one, so
/// `rfc_seed3` became `rfc_seed10`, `wc_seed2` `wc_seed3`, `dm_seed1` `dm_seed2`, `sfk_seed8`
/// `sfk_seed1` and `rfk_seed106` `rfk_seed1`. The random-party chains (seeds 106 and 1958) keep
/// their phases; a wipe golden whose phase cleared first plays on past the clear until a run
/// wipes, as `dmn_seed1958_party57` did. `rfc_invite_seed1` was re-answered choice by choice
/// (option 0, the vendor's second offer left), and `rfc_offline_seed6` acknowledges and goes
/// offline at its run's new `RunFinished`.
///
/// Issue #68 I68.5 (every spec pool grew to 8+, with new gambit rules) re-picked them all by the
/// same rule; seed 10 no longer wipes RFC, so `rfc_seed10` went back to `rfc_seed3`.
const OUTCOMES: &[(&str, &str, Option<&str>)] = &[
    ("rfc_seed1", "cleared", Some(RFC)),
    ("rfc_seed6", "cleared", Some(RFC)),
    ("rfc_seed3", "wiped", Some(RFC)),
    ("wc_seed1", "cleared", Some(WC)),
    ("wc_seed3", "wiped", Some(WC)),
    ("dm_seed8", "cleared", Some(DM)),
    ("dm_seed2", "wiped", Some(DM)),
    ("sfk_seed14", "cleared", Some(SFK)),
    ("sfk_seed1", "wiped", Some(SFK)),
    ("bfd_seed106", "cleared", Some(BFD)),
    ("bfd_seed49", "wiped", Some(BFD)),
    ("rfk_seed1", "cleared", Some(RFK)),
    ("rfk_seed141", "wiped", Some(RFK)),
    ("sml_seed1958", "cleared", Some(SML)),
    ("sml_seed106_party33", "wiped", Some(SML)),
    ("sma_seed1958", "cleared", Some(SMA)),
    ("sma_seed106_party35", "wiped", Some(SMA)),
    ("smc_seed1958", "cleared", Some(SMC)),
    ("smc_seed1958_party34", "wiped", Some(SMC)),
    ("rfd_seed1958", "cleared", Some(RFD)),
    ("rfd_seed1958_party34", "wiped", Some(RFD)),
    ("uld_seed1958", "cleared", Some(ULD)),
    ("uld_seed1958_party35", "wiped", Some(ULD)),
    ("zf_seed1958", "cleared", Some(ZF)),
    ("zf_seed1958_party43", "wiped", Some(ZF)),
    ("mar_seed1958", "cleared", Some(MAR)),
    ("mar_seed1958_party42", "wiped", Some(MAR)),
    ("st_seed1958", "cleared", Some(ST)),
    ("st_seed1958_party45", "wiped", Some(ST)),
    ("brdd_seed1958", "cleared", Some(BRDD)),
    ("brdd_seed1958_party48", "wiped", Some(BRDD)),
    ("brdu_seed1958", "cleared", Some(BRDU)),
    ("brdu_seed1958_party54", "wiped", Some(BRDU)),
    ("lbrs_seed1958", "cleared", Some(LBRS)),
    ("lbrs_seed1958_party53", "wiped", Some(LBRS)),
    ("ubrs_seed1958", "cleared", Some(UBRS)),
    ("ubrs_seed1958_party58", "wiped", Some(UBRS)),
    ("dme_seed1958", "cleared", Some(DME)),
    ("dme_seed1958_party54", "wiped", Some(DME)),
    ("dmw_seed1958", "cleared", Some(DMW)),
    ("dmw_seed1958_party57", "wiped", Some(DMW)),
    ("dmn_seed1958", "cleared", Some(DMN)),
    ("dmn_seed1958_party57", "wiped", Some(DMN)),
    ("scholo_seed1958", "cleared", Some(SCHOLO)),
    ("scholo_seed1958_party57", "wiped", Some(SCHOLO)),
    ("stratmg_seed1958", "cleared", Some(STRATMG)),
    ("stratmg_seed1958_party55", "wiped", Some(STRATMG)),
    ("stratse_seed1958", "cleared", Some(STRATSE)),
    ("stratse_seed1958_party57", "wiped", Some(STRATSE)),
    ("rfc_offline_seed6", "cleared", Some(RFC)),
    ("rfc_invite_seed1", "cleared", Some(RFC)),
    ("rfc_pause_seed1", "none", Some(RFC)),
    ("hub_seed1", "none", None),
];
const RFC: &str = "dungeon:ragefire_chasm";
const WC: &str = "dungeon:wailing_caverns";
const DM: &str = "dungeon:deadmines";
const SFK: &str = "dungeon:shadowfang_keep";
const BFD: &str = "dungeon:blackfathom_deeps";
const RFK: &str = "dungeon:razorfen_kraul";
const SML: &str = "dungeon:scarlet_monastery_library";
const SMA: &str = "dungeon:scarlet_monastery_armory";
const SMC: &str = "dungeon:scarlet_monastery_cathedral";
const RFD: &str = "dungeon:razorfen_downs";
const ULD: &str = "dungeon:uldaman";
const ZF: &str = "dungeon:zul_farrak";
const MAR: &str = "dungeon:maraudon";
const ST: &str = "dungeon:sunken_temple";
const BRDD: &str = "dungeon:blackrock_depths_detention_block";
const BRDU: &str = "dungeon:blackrock_depths_upper_city";
const LBRS: &str = "dungeon:blackrock_spire_lower";
const UBRS: &str = "dungeon:blackrock_spire_upper";
const DME: &str = "dungeon:dire_maul_east";
const DMW: &str = "dungeon:dire_maul_west";
const DMN: &str = "dungeon:dire_maul_north";
const SCHOLO: &str = "dungeon:scholomance";
const STRATMG: &str = "dungeon:stratholme_main_gate";
const STRATSE: &str = "dungeon:stratholme_service_entrance";

// [SIM-070] [TEST-030] [TEST-031]
#[test]
fn goldens_replay_to_their_hashes() {
    let content = content();
    let mut failed = Vec::new();
    for (name, text) in GOLDENS {
        let script: Script = serde_json::from_str(text).unwrap();
        assert_eq!(script.name, *name, "a golden's name is its file name");
        match replay::check(&content, &script) {
            Status::Match => println!("golden: {name} match"),
            Status::Stale { recorded, loaded } => {
                println!("golden: {name} STALE (recorded {recorded}, loaded {loaded})")
            }
            Status::Mismatch { expected, got } => {
                println!("golden: {name} MISMATCH expected {expected:?} got {got:?}");
                failed.push(*name);
            }
        }
    }
    assert!(failed.is_empty(), "golden mismatch: {failed:?}");
}

/// Why `script` does not exercise what its golden promises, if it does not:
/// a rejected or never-applied command, an offline catch-up past the last
/// tick (never played), an offline catch-up that plays no run, or a
/// hub-only script whose talent, equip or sell had no effect. The hashes
/// alone cannot tell: `just golden-update` re-records whatever a script
/// does, so a retune that locks a dungeon or invalidates an item id would
/// otherwise leave a matching golden that covers nothing.
fn exercised(content: &Arc<ContentDb>, script: &Script) -> Result<(), String> {
    if let Some((tick, _)) = script.offline.iter().find(|(t, _)| t.0 >= script.ticks) {
        return Err(format!(
            "offline catch-up at tick {} is never played",
            tick.0
        ));
    }
    let (mut offline_runs, mut talent, mut equip, mut sell) = (0, false, false, false);
    let out = replay::run(content, script, |_, events| {
        for e in events {
            match &e.kind {
                EventKind::OfflineSimulated { report } => offline_runs += report.runs,
                EventKind::TalentPicked { .. } => talent = true,
                EventKind::ItemEquipped { .. } => equip = true,
                EventKind::ItemSold { .. } => sell = true,
                _ => {}
            }
        }
    });
    for (i, result) in out.results.iter().enumerate() {
        match result {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(format!("command {i} rejected: {e:?}")),
            None => return Err(format!("command {i} never applied")),
        }
    }
    if !script.offline.is_empty() && offline_runs == 0 {
        return Err("the offline catch-up played no run".to_owned());
    }
    if script.name.starts_with("hub_") && !(talent && equip && sell) {
        return Err(format!(
            "hub script: talent {talent}, equip {equip}, sell {sell}"
        ));
    }
    Ok(())
}

// [TEST-032] [TEST-031] every fresh golden exercises what it promises:
// all its commands apply, its offline catch-up plays runs, the hub-only
// script picks a talent, equips and sells. Stale goldens are skipped.
#[test]
fn every_golden_exercises_its_promise() {
    let content = content();
    let hash = replay::content_hash(&content);
    let mut failed = Vec::new();
    for (name, text) in GOLDENS {
        let script: Script = serde_json::from_str(text).unwrap();
        if script.content_hash != hash {
            println!("golden: {name} stale, not checked");
            continue;
        }
        if let Err(why) = exercised(&content, &script) {
            failed.push(format!("{name}: {why}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

// [TEST-032] the check above catches the ways a re-recorded golden can
// stop covering anything: a locked WC `StartRun` rejected after an RFC
// wipe (the "wipe" is then RFC's), an `Equip` of a missing item in the
// hub script, an offline catch-up of zero ticks.
#[test]
fn a_golden_that_exercises_nothing_is_caught() {
    let content = content();
    let script = |name: &str| -> Script {
        let text = GOLDENS.iter().find(|(n, _)| *n == name).unwrap().1;
        serde_json::from_str(text).unwrap()
    };
    let hash = replay::content_hash(&content);
    if script("rfc_seed3").content_hash != hash
        || script("hub_seed1").content_hash != hash
        || script("rfc_offline_seed6").content_hash != hash
    {
        println!("golden set: stale, not run");
        return;
    }
    // RFC wipe, then a StartRun into the still-locked WC.
    let mut wc = script("rfc_seed3");
    let end = wc.ticks;
    wc.commands
        .push((idle_sim::Tick(end), idle_sim::Command::AcknowledgeSummary));
    let start = wc
        .commands
        .iter()
        .find_map(|(_, c)| match c {
            idle_sim::Command::StartRun { guild_members, .. } => Some(guild_members.clone()),
            _ => None,
        })
        .unwrap();
    wc.commands.push((
        idle_sim::Tick(end),
        idle_sim::Command::StartRun {
            dungeon: idle_content::id::DungeonId::new("dungeon:wailing_caverns").unwrap(),
            guild_members: start,
            modifiers: vec![],
        },
    ));
    wc.ticks = end + 10;
    let why = exercised(&content, &wc).unwrap_err();
    assert!(why.contains("rejected"), "{why}");
    // An Equip of an item the guild does not own.
    let mut hub = script("hub_seed1");
    for (_, c) in &mut hub.commands {
        if let idle_sim::Command::Equip { item, .. } = c {
            *item = idle_sim::state::ItemInstanceId(999);
        }
    }
    assert!(exercised(&content, &hub).is_err());
    // A zero-length offline catch-up plays no run; one past the end never plays.
    let mut off = script("rfc_offline_seed6");
    off.offline[0].1 = 0;
    assert!(exercised(&content, &off).unwrap_err().contains("no run"));
    let mut off = script("rfc_offline_seed6");
    off.offline[0].0 = idle_sim::Tick(off.ticks);
    assert!(
        exercised(&content, &off)
            .unwrap_err()
            .contains("never played")
    );
}

// [TEST-032] [DGN-005] the golden set covers what spec 12 §3.4 lists: each
// golden's recorded outcome is the one its row promises, each ends in the
// dungeon its row names, and every dungeon in content has a clear and a wipe.
#[test]
fn golden_set_covers_test_032() {
    assert_eq!(GOLDENS.len(), OUTCOMES.len());
    let db = content();
    for (_, d) in db.table::<idle_content::id::kind::Dungeon>().iter() {
        for want in ["cleared", "wiped"] {
            assert!(
                OUTCOMES
                    .iter()
                    .any(|(_, o, g)| *o == want && *g == Some(d.id.as_str())),
                "{}: no {want} golden",
                d.id
            );
        }
    }
    for ((name, text), (oname, outcome, dungeon)) in GOLDENS.iter().zip(OUTCOMES) {
        assert_eq!(name, oname, "OUTCOMES follows GOLDENS");
        let script: Script = serde_json::from_str(text).unwrap();
        let expect = script.expect.as_ref().expect("a golden has expect");
        assert_eq!(expect.outcome, *outcome, "{name}");
        let last_run = script.commands.iter().rev().find_map(|(_, c)| match c {
            idle_sim::Command::StartRun { dungeon, .. } => Some(dungeon.as_str()),
            _ => None,
        });
        assert_eq!(last_run, *dungeon, "{name}");
    }
    let script = |name: &str| -> Script {
        let text = GOLDENS.iter().find(|(n, _)| *n == name).unwrap().1;
        serde_json::from_str(text).unwrap()
    };
    assert!(!script("rfc_offline_seed6").offline.is_empty());
    let content = content();
    // [TEST-031] a stale golden is not run; re-record it first.
    let fresh = |s: &Script| s.content_hash == replay::content_hash(&content);
    if !fresh(&script("rfc_invite_seed1")) || !fresh(&script("rfc_pause_seed1")) {
        println!("golden set: invite/pause goldens stale, not run");
        return;
    }
    // Every choice answered by the player, the invite accepted.
    let (mut recruited, mut by_policy) = (false, false);
    replay::run(&content, &script("rfc_invite_seed1"), |_, events| {
        for e in events {
            match &e.kind {
                EventKind::HeroRecruited { .. } => recruited = true,
                EventKind::ChoiceResolved {
                    by: ResolvedBy::Policy,
                    ..
                } => by_policy = true,
                _ => {}
            }
        }
    });
    assert!(recruited && !by_policy);
    // Paused: from the first choice on (the entrance event since issue #17,
    // spec 06 §3.11), no tick moves time or emits an event.
    let mut quiet_ticks = 0;
    let mut waiting_at = None;
    replay::run(&content, &script("rfc_pause_seed1"), |game, events| {
        if let Some(choice) = game.pending_choice() {
            let at = *waiting_at.get_or_insert(game.now());
            assert_eq!(game.now(), at);
            if events.is_empty() {
                quiet_ticks += 1;
            }
            assert_eq!(choice.kind, idle_content::common::ChoiceKind::EventDecision);
        }
    });
    assert!(quiet_ticks >= 500, "{quiet_ticks}");
}
