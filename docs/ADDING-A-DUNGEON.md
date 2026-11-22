# Adding a dungeon

This is the checklist from "an issue says add dungeon X" to "merged on `main`". It was written
from adding Shadowfang Keep (issue #31, `../planning/issues/completed/issue-31.md`), so each step
gives the SFK files as the model. Blackfathom Deeps (issue #32,
`../planning/issues/completed/issue-32.md`) followed it next, then Razorfen Kraul (issue #40,
`../planning/issues/completed/issue-40.md`), the first after v1 to raise the level cap inside its own
plan and the first post-v1 tiled map, then Scarlet Monastery: Library (issue #43,
`../planning/issues/completed/issue-43.md`), the first dungeon on a map it shares with other
dungeons and the first with two bosses, then the Armory (issue #44), the second dungeon on that map,
then the Cathedral (issue #45), the third on it, the first to reuse other dungeons' creatures and
the first with a two-unit finale and a resurrection, then Razorfen Downs (issue #46), the first
with two bosses that have no spawn row and a boss whose add wave wakes at a health mark, then
Uldaman (issue #47), a cap raise to 50, a one-WMO map on its own, a three-unit boss pack and the
widest band yet (35–47), then Zul'Farrak (issue #48), the first outdoor dungeon (a walk on open
terrain), the first fixed event node that chains fights, and a boss node of two packs back to back,
then Maraudon (issue #49), a cap raise to 55, vanilla's three wings folded into one run, the most
kits (22 trash, 10 boss and add) and boss nodes (eight), three add waves and the longest walk yet,
then the Temple of Atal'Hakkar (issue #52), twelve boss nodes and an event that summons its boss,
then Blackrock Depths (issue #53), the first map split into two dungeons (the Detention Block and
the Upper City), the last cap raise (60), a random champion drawn from an event's outcome table,
boss sequences of paired bosses, an `optional` boss healer and a boss table built from a chest,
then Blackrock Spire (issue #54), the second split map (Lower and Upper Blackrock Spire, split by
height alone), the first band stopped at the last cap with creatures above it, the first parts
named by their vanilla names, and two event nodes that bring their bosses, then Dire Maul
(issue #55), three dungeons in one issue (East, West and North, one per vanilla wing) on a map
whose wings share one interior WMO, all three past the last cap, then Scholomance (issue #56), a
tiled map whose tiles place one WMO, four floors in one walk, two summoned bosses with stand-ins
from two sources, and a scripted gate kept against `--orders`' shortest.
What each taught is folded into the steps. The design rules come from spec 14 §3
(`../planning/specs/14-dungeons.md`). This file is the procedure. The `/add-dungeon` project skill
(`.claude/skills/add-dungeon/SKILL.md`) pulls the facts from the dump, then drafts the spec-14
section and the issue plan in the shape below.

No step needs production Rust (`[DGN-006]`). A step that seems to need it is a bug in an earlier
step, or a need the plan must name. Nothing in the procedure lists dungeons by hand. The exporter,
path-author, the wenilla examples and the "every dungeon" tests all read content or a data file. The
few per-dungeon places that stay on purpose are listed in step 8.

## Before you start

- **The owner approves first.** A dungeon is an issue plan (`docs/ISSUE-WORKFLOW.md`): `/triage-issue`
  writes it, the owner `/approve`s it, and `/continue-dev issue N` works it one task per session.
  The spec-14 section is task 1 of that plan, and spec 14 `[DGN-001]` says it is accepted before
  any content lands.
- **What needs what:**

  | Needs | Steps |
  |---|---|
  | The vmangos dump (`data/vmangos/mysql-dump/mangos.sql` in the main checkout; `tools/vmangos-export/SOURCE.md`) | 1, 2, 3 |
  | The client at `/mnt/h/WOW-IDLE/Data` | 5, 6, 7 |
  | `just check-wenilla` (wenilla-profile build) | after 5 and 7 |
  | The owner's eyes | 6 (hall view framing), 10 |

- **Builds.** Cargo builds have hung WSL and filled `C:` before. Run `df -h /mnt/c` before a big
  build, keep `CARGO_BUILD_JOBS=4`, and do not change profiles. `path-author` is a `--release`
  build and `check-wenilla` is a wenilla-profile build. If either target is cold in your worktree,
  stop and ask the owner on the issue before starting it. I31.4 did: the owner answered
  `/continue a`, cold `check-wenilla` in the worktree. For BFD the owner answered `/continue b`
  twice: `path-author` rebuilt in the main checkout's warm release target (9 s, same source) and
  run against the worktree's content (I32.4), and `check-wenilla` run once on `main` after the
  final merge (I32.5). Offer both as options when you ask. For RFK the owner made that answer
  standing ("stop blocking for this, do b in the future", issue #40): run `path-author` from the
  main checkout's warm release target against the worktree's content, and run `check-wenilla` on
  `main` after the final merge, without asking. Other cold builds still ask.
- **A worktree has no `data/`.** The dump and `data/client` live in the main checkout only. Pass the
  dump's full path as the recipe's argument (`just export
  /home/jared/wow-dungeon-idle/repo/data/vmangos/mysql-dump/mangos.sql`, the same for
  `export-check`), and run `asset-derive`/`asset-export` from main's warm release binary (I40.6).
- **Goldens move with content.** Every step that changes `content/base` (except a `path.json`,
  which is outside the hash) changes `content_hash`. Run `just golden-update`, check that each
  golden keeps its outcome (`crates/idle-sim/tests/golden.rs` `OUTCOMES`), and say why in the commit.

## The steps

Each step below is one plan task, more or less. Issue #31's task ids are in brackets.

### 0. Level cap check [I31.5–I31.7]

```bash
just levels <top of the dungeon's level_range> --strict
```

For a top at or below `level_cap` this checks only what is already there (the listed talent tiers
up to the top, the gear bands, the base-stat rows): exit 0 means the cap already covers the dungeon,
so skip to step 1. Blackfathom Deeps (top 28) ran `just levels 28 --strict` at cap 30: exit 0, no
raise. A top above the cap is a raise to N, and the report also asks for a talent tier at N. When it
fails, the report lists what is missing, and the cap is raised first, as its own tasks, before any
dungeon content:

1. **Base stats and the cap** [I31.6]. `just levels N --write` extends every
   `content/base/classes/*.json` `base_stats` table to N (a text insertion; existing rows are
   never rewritten). Set `level_cap` in `content/base/tuning/progression.json`. Check that
   `xp_to_next` reaches N (it holds 59 entries). Add a band to `random_gear_bands` in
   `content/base/tuning/loot.json`, fill it with real items in `tools/vmangos-export/item_tags.json`
   (rules: `content/base/README.md`, "Starter gear"), and add stand-ins in
   `content/base/items/random_gear.json` only where vanilla has nothing. The Cathedral's `[45,49]`
   band (I45.2) found vendor whites for every armour slot at required level 45 (ten items) but no
   non-random weapon below Rare, so its seven weapons are stand-ins, each borrowing the display,
   icon and speed of a random-property Uncommon at 44–47 (which `[PROG-030]` skips). At 50 vanilla
   has even less: Uldaman's `[50,54]` band (I47.2) found five real items (three cloth greens,
   Bloodlust Gauntlets, Last Year's Mutton) and needed twelve stand-ins for the leather, mail,
   shield and weapon slots; no band has plate. Maraudon's `[55,59]` (I49.2) found seven real greens
   and needed ten stand-ins (every class's hands, mail chest and legs, the shield and the weapons),
   named "Warden's ..." so they read as one set. Blackrock Depths' `[60, 64]` (I53.3) found
   nothing: below Rare, required level 60 holds only a stat-less disguise and GM test gear, so
   the band is 17 stand-ins ("Forgeguard's ...") and `item_tags.json` did not change. **60 is
   the last cap** (spec 08 §3.2, vanilla's last level): `xp_to_next` gained a 60th entry
   (1 950 080), and from here on step 0 is only the check, never a raise. Add a `bracket_blue` tier
   in `content/base/tuning/gear_presets.json` and `content/base/items/bracket_blue.json` if a
   dungeon's max needs one. Then `just export` and `just export-check`. Tests that mean "the cap"
   read the tuning value; tests that pin a number stay as they are. Issue #31 found the cap meant in
   `crates/idle-sim/src/progression/tests.rs`, `crates/idle-sim/src/progression/talent_tests.rs`,
   `crates/idle-sim/tests/combat_view.rs`, `crates/idle-sim/src/run/tests/v1.rs` and
   `crates/idle-content/tests/content_base.rs`.
2. **A talent tier** [I31.7]. Add the level to `talent_tiers`. Give each of the 16 specs two
   talents at it in `content/base/talents/<class>.json`, each a hidden aura in
   `content/base/auras/talents.json` built from existing modifiers, with a `notes` line naming the
   vanilla talent. The 31-point talents ran out at tiers 30/35, so tier 40 (issue #43) drew on
   11-21 point talents and deep-tree improvements (Concussion Blow, Blessing of Kings, Pyroblast);
   check each icon is in the 1.12 client (`Spell_Fire_FlameShadow` is not). Tier 45 (issue #45,
   I45.3) took what each spec's own tree had left (Improved Sunder Armor, Lasting Judgement, Shadow
   Reach, Totemic Mastery, ...) and otherwise the neighbouring tree's capstones (Mortal Strike, Power
   Infusion, Arcane Power, Bestial Wrath), a magnitude step above the tier before; never a vanilla
   talent the spec already has. Tier 50 (issue #47, I47.3) found own-tree picks for about a third of
   its 32 talents (Flame Throwing, Vindication, Improved Life Tap, ...) and took the rest from the
   neighbouring trees (Monster Slaying, Lethality, Elemental Fury, Inner Focus); where even those
   ran out, a stronger rank of a lower tier's effect is fine if its `notes` say so (Balance's
   Nature's Grasp over tier 45's Nature's Reach). Its magnitudes, a step above tier 45's: 10 %
   school damage or healing, 7 % all-school, 6 % crit, 5 % reduction, 15 % cost or cast time.
   Tier 55 (issue #49, I49.3) found all 32 without the stronger-rank fallback by taking the
   utility and defensive talents earlier tiers passed over (Improved Disarm, Deflection, Spell
   Warding, Elemental Warding, Improved Fire Ward, Fel Stamina, Iron Will) and recasting them as
   damage taken, maximum health or threat, plus the leftovers of the class's other trees (Omen of
   Clarity for Feral, Moonfury for Restoration, Precision for Retribution). Its magnitudes: 12 %
   school damage, healing or health, 8 % all-school, 7 % crit, 6 % reduction, 18 % cost or cast
   time, 10 % tank threat. Borrowing within one class makes same-name clashes common: ten tier-55
   auras needed a spec suffix (`_prot`, `_holy`, `_ret`, `_feral`, `_resto`, `_balance`).
   Tier 60 (issue #53, I53.4) found all 32 the same way, 18 from the spec's own tree and 14 from
   the class's other trees, with twelve suffixed ids; its magnitudes: 14 % school damage, healing
   or health, 9 % all-school, 8 % crit, 7 % reduction, 20 % cost or cast time, 12 % threat.
   Two talents may share a vanilla name (Holy's and Retribution's
   Benediction): give the later aura a suffix (`aura:talent.paladin.benediction_holy`). List the
   default first among the tier's options, as `policy:talent_pick` takes the first. Append each spec's first new talent to that spec's `default_talents` in
   `content/base/classes/<class>.json`, so random heroes get it. A talent that needs a new effect
   primitive is swapped for one that does not.
3. `just levels N --strict` exits 0. The validator bounds `[ABIL-040]` unlock levels by `level_cap`,
   so no code changes.
   Two traps from RFK's cap raise to 35 (I40.2–I40.3): once `level_cap` is N, `levels N --strict`
   no longer asks for a tier at N (a target at the cap needs no new tier, issue #32), so the proof
   that tier N is covered is `just validate` and the talent test, not that report. And tests with
   their own content copies need the new level too: the idle-sim gear test pack
   (`crates/idle-sim/tests/packs/gear/tuning/loot.json`) needs the new gear band, and
   `crates/idle-sim/src/combat/tests/kits.rs`'s level-25 trainees take only talent tiers up to 25
   (with tier 35 the training healers skipped Swiftmend and Power Word: Shield). Add a
   `talent_tier_<N>_unlocks_at_<N>` test to `crates/idle-sim/src/progression/talent_tests.rs`. Where
   vanilla has no vendor white at the band's required level, use stand-ins (RFK's `[35,39]` band:
   12 real greens and 4 stand-ins).
4. **Pace** [I31.11, step 9 below]. `balance/targets.json` keeps `career_level_25` (the owner's
   8–12 h) and bands `career_level_cap` for the new cap. The old cap's band becomes a fixed row
   (`career_level_45` at 58–80 h when the cap went to 50, I47.2), checked in
   `crates/idle-headless/tests/career.rs`, and `just career` needs enough hours for the new cap at
   p90 (120 h for 50). If the pace misses, retune only the new
   levels' `xp_to_next` entries first. That was not enough for the Library (issue #43): the career
   farms the new dungeon from about level 19 (step 9), and its scales could not hold both
   `career_level_25` and `healer_matters`, so levels 16–24 moved too (×0.7, logged in spec 08). An
   `xp_to_next` change moves every ladder seed: re-check the goldens' outcomes, `career.json`'s seed
   and the app tests that pin a seed (`crates/idle-app/tests/app/summary.rs`).

A raise inside a dungeon plan puts the cap tasks first, right after the spec task, so the dungeon's
content lands on the new cap (issue #40: I40.2, I40.3).

**A dungeon above the last cap.** Upper Blackrock Spire's elites and bosses are 58–62, but 60 is
the last cap, and `[DGN-004]` keeps a `level_range` at or below it. Its band stops at the cap
(`[58, 60]`, spec 14 §3.2 "Levels", issue #54 D2): generated randoms clamp to 58–60, and the
creatures export at their dump levels above the band, as BRD's Cronies sit below theirs. No tool
changed: the exporter's `classlevelstats` rows run to 63, so 61–62 export as any level (I54.7).
`just levels 60 --strict` exits 0 and nothing is raised; a hero below 60 takes kill XP by the
creature's level, and a level-60 hero takes none, as before.

The spec edits for a cap raise are spec 08 §3.2/§3.6 (cap, tier, band), spec 04 §4.1 and spec 12
§3.6. Each spec gets a change-log line naming the issue.

### 1. Spec 14 section [I31.1]

Add a section to `../planning/specs/14-dungeons.md` in §4's shape, with `[DGN-NNN]` tags after the
last used: interior (map id, tiled or one WMO, interior WMO path; see "Reading the interior" below), levels and unlock (`level_range`
from the exported creatures' levels, `tier` = ladder position, `unlock_requires` = the previous
dungeon), the segment and zone outline with bosses in walk order and the final boss at
`clear_at_node`, trash packs per zone from the map's spawns, boss mechanics in spec 05 terms only,
notable loot checked against the dump, the clear chest, the run modifier, the prelude event and the
tuning targets. Anything spec 05 cannot express is simplified and says so; it never becomes a new
primitive. Add the dungeon's line to the planning README if the plan says to. The `/add-dungeon`
skill drafts this section.

**Reading the interior.** For a one-WMO map (no ADT tiles), the map's WDT names the interior WMO in
its `MWMO` chunk. Read it; don't guess from the folder. `world/wmo/dungeon/kl_blackfathom/` holds
`blackfathom.wmo`, `blackfathom_instance.wmo` and their `_NNN` group files, and only
`blackfathom_instance.wmo` is in `world/maps/blackfathom/blackfathom.wdt`'s `MWMO`. The other root
WMO in the folder is the outside, which the hall view uses (step 6). WDT and ADT chunks are a
4-byte reversed tag and a little-endian `u32` size, so a few lines of Python read `MWMO`.
Uldaman's map 70 is the same shape: its WDT names `kz_uldaman/kz_uldaman_b.wmo`, and the folder's
other root, `kz_uldaman_a.wmo`, is the outside, placed on map 0 (Eastern Kingdoms) near the exit.
A map that holds one dungeon needs no `spawn_bounds`, however many spawns it has (326 for Uldaman).

**A client folder spelled unlike the dungeon.** `Map.dbc` names map 349's folder `Mauradon`
(vanilla's spelling), but the WMO folder is `kl_maraudon/` and the loading screen
`LoadScreenMaraudon.blp`. Read every client path from the client; don't derive one from another.
The slug, the path-author entry and the aliases follow the dungeon's name (`maraudon`, aliases
`mara`, `mar`), never the folder's misspelling (issue #49). A loading screen can be misspelt
even where the folder is not: Stratholme's is `LoadScreenStrathome.blp` (patch.MPQ), and
`LoadScreenStratholme.blp` does not exist. Take the name from `LoadingScreens.dbc` (its
`InstanceStratholme` row names the file) and confirm it with `mpqx`, rather than trying spellings
(issue #57).

**Vanilla wings in one run.** Maraudon is three vanilla wings (purple, orange, the inner Earth Song
Falls) on one map with two entrances and two exits, played here as one dungeon (the owner's
issue #49), unlike Scarlet Monastery's wings, which are four dungeons on a shared map. The whole
map is the dungeon, so there is no `spawn_bounds`. Pick one entrance as the start (the other is
left out, never a second start) and order the bosses so the walk crosses every wing end to end:
Maraudon enters by the purple entrance (3134), takes Vyletongue, crosses into the orange wing for
Noxxion and Razorlash, comes back west to Celebras and drops into the falls for the inner four.
The hall view's exterior is the chosen entrance's exit. Expect the most kits, the longest walk
(step 5) and a slower career (step 9).

A **tiled** map (SFK, the Deadmines, RFK) has ADT tiles and an empty WDT `MWMO`. The interior is
the WMO the tiles' own `MWMO` chunks name: RFK's
`world/maps/razorfenkraulinstance/razorfenkraulinstance.wdt` has six tiles, and four of them
(`razorfenkraulinstance_28_27.adt` and so on) place `kl_razorfen/razorfenkraul_instance.wmo`. Razorfen Downs' `RazorfenDowns.wdt` has 24 tiles, and only
two (`RazorfenDowns_29_27.adt`, `_30_27.adt`) place a WMO, `kl_razorfen/razorfendowns_instance.wmo`:
read every tile, most of a tiled map's tiles place nothing.

An **outdoor** map (Zul'Farrak's `TanarisInstance`, 21 tiles of desert) may place no dungeon WMO
at all, only small buildings. Then `interior.wmo` is the map's main building where the walk starts
(spec 13 §6): Zul'Farrak's city gate, `kalimdor/buildings/tanarisruins/tanarisruins15.wmo`, placed
by `TanarisInstance_30_29.adt` 30 yards from the entrance. When the continent's exit tile places the
same building (`Kalimdor_37_44.adt` places that gate), the hall view uses it too: the gate seen from
outside (I48.4).

**The exterior** for the hall view is placed on the continent's map. Take the exit point of the
dungeon's own `areatrigger_teleport` (the "- Exit" row) and work out its tile: ADT
`<continent>_<a>_<b>.adt` with `a = floor(32 - y / 533.333)` and `b = floor(32 - x / 533.333)`.
RFK's exit (-4463.3, -1664.3) on map 1 is `kalimdor_35_40.adt`; its `MWMO` (and its neighbour
`kalimdor_34_40.adt`'s) names `kl_razorfen/razorfenkraul.wmo`.

**Reading the client.** `just asset-manifest` lists only the manifest (`files.txt`), not the client,
so a file the game has not used yet is not in it, and a worktree has no `data/client`. Read any
client file through the patch chain with wenilla's `mpqx` (`benilla-formats`; a debug build is at
`~/wow-dungeon-idle/wenilla/target/debug/mpqx`):
`mpqx /mnt/h/WOW-IDLE/Data world/maps/<folder>/<folder>.wdt /tmp/x.wdt`. It prints the archive it
read from and exits 2 on a delete-marked path. Use it for the WDT, the ADTs and the loading screen.

**A map shared by several dungeons.** Map 189 (`MonasteryInstances`) holds all four Scarlet
Monastery wings, each with its own `areatrigger_teleport` entrance (Graveyard 45, Library 614,
Armory 612, Cathedral 610). `dump_facts.py --map` prints the whole map's spawns, so its creature list
mixes the wings: tell them apart by position. Read the `creature` rows' positions for the
dungeon's bosses and its entrance's target point, and draw a box round them that holds no other
wing's spawn (the Library's spawns are all at x 120–280, y −206 to −445; the nearest other wing's
start at x 1630). The box goes in the exporter's `spawn_bounds` (step 2); without it path-author
would size its nav grid round every wing (a WSL out-of-memory risk). The box's tile is
`<folder>_<floor(32 - y/533.333)>_<floor(32 - x/533.333)>.adt` on the instance map, as for an
exterior below; the Library's is `MonasteryInstances_32_31`, so its box is that tile,
`[0, -533.33, 533.33, 0]`; the Armory's spawns are at x 1630–1965, so its box is its tile,
`MonasteryInstances_32_28`, `[1600, -533.33, 2133.33, 0]`. Several dungeons may share a map when
every row on it has a box and no two boxes overlap (boxes touching at an edge count as overlapping,
so give a neighbour a gap); the exporter stops on a second box-less row (`map_id N is another
dungeon's (<other>)`) or on overlapping boxes (issue #44, I44.2). Read the tile from the spawns, not
from the entrance's target point alone, and check the box holds no spawn of a wing already in.
A box need not be one tile: the Cathedral's spawns (x 865–1202, y 1322–1463) straddle
`MonasteryInstances_29_29` and `_29_30`, so its box is `[533.33, 1066.67, 1400, 1600]` (I45.4),
which leaves x ≥ 1400 free for the Graveyard. Critters inside the box (its four Rabbits) are fine:
they have no kit and only join the report's "Spawned, no kit" list. After the export, check the
other wings' `generated/spawns/*.json` did not change.

**Wings that share one interior WMO** (Dire Maul, map 429, issue #55). Scarlet Monastery's wings are
apart on a tiled map; Dire Maul's three are one WMO, `kl_diremaul/kl_diremaul_instance.wmo`, which
every wing's `interior.wmo` names (spec 14 §3.2). The boxes keep the spawns apart, not the scene:
each run loads the whole interior, and only the box decides which spawns are its creatures. So a
wing's walk must stay in its own box (step 5), and the app frees the shared model once per run
(`models_freed.rs`'s `every_run_leaves_no_model_behind` holds every run of the `check` script to it). The hall view is shared too (`kl_diremaul.wmo` on map 1),
but each wing has its own camera at its own exit; `content_base.rs`
`two_dungeons_may_share_an_interior` allows a shared hall view only for one-portal parts, so wings
that start apart get their own (I55.8). **Census three wings at triage.** Draft all three rows'
boxes and run `dump_facts.py --dungeon` on each: Dire Maul's 2D boxes (East `[-400, -1000, 400,
-145]`, West `[-400, 150, 239.99, 1200]`, North `[240, -144.99, 1200, 1200]`, West and North 0.01
apart) held 279, 318 and 265 of the map's 862 spawns, none in two and none in none, and no export
task moved them. Write all three rows in the first export task, so the report's "held by no
dungeon" list is empty for the map from the start. One `areatrigger_teleport` entrance per wing
(East has three, West two): pick the one whose walk is shorter (West's 3187, 2455 yards against
3186's 2480), not by the row's number.

**A map split into several dungeons.** One large map may become several dungeons, as Blackrock
Depths (map 230) became the Detention Block and the Upper City (issue #53, spec 14 §3.2
`[DGN-072]`). The same `spawn_bounds` carry it, as a list of boxes:

- **Choose the line** at the map's own gates first: a door, a bridge, a lock. Where it falls is the
  owner's call (BRD's is the Shadowforge Lock: "everything past the Shadowforge Lock is the Upper
  City"). Put the options and the bosses on each side in the plan's owner decisions.
- **Census per part.** Draft the boxes, then `dump_facts.py --dump <dump> --dungeon <slug>` prints
  one row's part (its map, only the spawns its boxes hold, with the exporter's rule). The parts'
  spawn counts plus the report's unheld list must add up to `--map`'s total, and every boss must
  land on its own side.
- **Write the boxes.** A row's `spawn_bounds` is one box or a list; each box is `[x0, y0, x1, y1]`
  (every z) or `[x0, y0, z0, x1, y1, z1]` where floors stack (BRD's Lock bridge and West Garrison
  sit over the Dark Iron Highway, the Grim Guzzler over the Black Anvil). One row's boxes may
  overlap; no box of one row may meet another row's in x, y and z (touching edges meet, and a 2D box
  meets every z), so keep edges 0.01 short of a neighbour's.
- **The report list must be empty for the map.** `export_report.txt`'s "On a shared map, held by
  no dungeon" names every spawn on a shared map no row holds (`map <id>: spawn:<guid> <entry> <name>
  (x, y, z)`). On a split map that is a gap in the boxes: widen a box until the map has no line
  there. (Map 189's Graveyard spawns are listed until a Graveyard row takes them.)
- **A creature that stands in both parts** gets one kit, in the part where most of it stands; the
  other part's spawns of it join that part's "Spawned, no kit" list, or the kit check stops the
  export if the kit's own part holds none.
- **The parts may share the portal.** Two `tools/path-author/dungeons.json` entries may name the
  same `entrance` and `entrance_trigger`. A part's walk may cross the other part's rooms with
  `encounters: false` on those waypoints (the Upper City's walk crosses the East Garrison).
- **Each part is a whole dungeon:** its own tier and band, unlock, modifier, prelude, chest,
  goldens and spec section. The slug is `<map name>_<part>` (`blackrock_spire_lower`), and the
  display name is vanilla's own where vanilla names the part ("Lower Blackrock Spire", issue #54
  D1), else "<Map>: <Part>".
- **Plan shape:** one exporter-row task may write both parts' rows and boxes, and the parts' export
  tasks then follow it, each under its own dungeon.
- **What BRD's split taught** (issue #53). Census the boxes at triage, with `--dungeon` on drafted
  rows: BRD's boxes (Detention Block 5, Upper City 4; 573 and 522 spawns) were checked then, and no
  export task had to move them (I53.5). Draw the line at a gate, not at a boss count: rev 2 of the
  plan split at the Grim Guzzler, and the owner moved it to the Shadowforge Lock (rev 3), which
  gave the parts 8 and 10 boss nodes. A part's walk may still
  graze the other part's box where the rooms meet (the Detention Block's `vault_passage` crosses
  the Guzzler box's corner for about 12 yards with no arena there): the boxes decide spawns, not
  the walk, so that is fine as long as no arena stands in the other box. Eleven creatures stand in
  both parts; each kitted one has one kit, on the side most of it stands (the Fireguard Destroyer,
  10 in the Detention Block and 35 in the Upper City, is an Upper City kit; the Twilight Emissary,
  17 and 1, a Detention Block one).
- **Always-spawned "rares".** The dump ranks four of BRD's bosses `rare elite` (Lord Roccor,
  Pyromancer Loregrain, Warder Stilgiss, Verek), but none has a `pool_creature` row: they stand
  there every run, each with a boss table. Spec 14's rare rule (issue #31 D4) is for chance spawns
  that `event:wandering_rare` covers, so these are bosses (issue #53 D7); a pooled chance spawn
  (Panzor) stays out. Check `pool_creature` before leaving a `rare elite` out.
- **Loot from a chest, not a creature.** Doom'rel's reward is the Chest of the Seven, a
  `gameobject` whose loot is in `gameobject_loot_template`, which `dump_facts.py` does not read; his
  `creature` row has no table (`loot_id` 0). `overrides/loot/` only replaces a generated table, so
  it cannot hold it. His exporter kit names an authored table instead (`"loot": "loot:doomrel"`, in
  `content/base/loot/<slug>.json`; the export stops if the dump already gives the creature one),
  and the chest's Rares go in `extra_items.txt` (I53.11). Read the chest's rows with a throwaway
  query of `gameobject_loot_template` by the chest's `data1` loot id.
- **A split by height alone** (Blackrock Spire, map 229, issue #54). Lower and Upper Blackrock
  Spire share one portal and part right after it, so no gate in x and y separates them: UBRS is
  the floors above the Dragonspine Door (gameobject 164725, z 71). Two 3D boxes per part carry it,
  cut at z 66 and z 100 where the Bloodaxe side (x ≤ −36, up to z 91) reaches under UBRS's top
  floors: LBRS `[[-400, -900, -100, 400, 100, 65.99], [-400, -900, 66, 59.99, 100, 99.99]]`,
  UBRS `[[60, -900, 66, 400, 100, 200], [-400, -900, 100, 59.99, 100, 200]]`. Find the margins
  in the census, not by eye: the highest LBRS spawn (Wyrmthalak, z 90.75 at x −22.6), the lowest
  UBRS spawn (z 70.92, x ≥ 85), the highest Scarshield (z 65.46). The triage census
  (`--dungeon` on the drafted rows: 417 and 182 of 599, none in both, none in neither) held
  through every export task, and no creature stood in both parts, so no kit was shared.
- **A portal per part, split at the city's gates** (Stratholme, map 329, issue #57). Each part
  has its own `areatrigger_teleport` entrance, as Dire Maul's wings, but the map is one city of 20
  open-sky tiles. The Main Gate has two rows 31 yards apart at the same gate (2216 "Right
  Entrance", 2217 "Left Entrance") and no exit row of its own: take the one whose walk is shorter
  (`--orders`: 2217 by 3.7 yards). The Service Entrance is 2214, "Back Entrance". The line is the
  city's own gates: Elders' Square, where the back entrance comes in, is closed off from the
  streets by two portcullises (`gameobject` 175377, 175372), and the Gauntlet Gates (175357,
  175356) lead on east. Read the gates' points from the map's `gameobject` rows, then draw the
  boxes round them. Under open sky one height is enough, so the boxes are 2D (Main Gate
  `[3300, -3559.99, 3769.99, -2850]`; the Service Entrance is Elders' Square plus everything east
  of x 3770). The triage census (319 and 168, none in both, none in neither) held through all six
  export tasks. Quote the margins: the Main Gate's southernmost spawn (y −3536.6, two Ghostly
  Citizens just north of the portcullises) and its easternmost (x 3737.0). Elders' Square holds
  street undead the Main Gate has more of (Skeletal Guardian: 56 and 11), so they are Main Gate
  kits, and the Service Entrance's square packs reuse them as they are (step 2).

**A boss with several spawn points.** Vanilla's random spawns (BFD's Lorgus Jett has three) export
as several rows in `generated/spawns/<slug>.json`. path-author takes the one nearest the walk; say
so in the section. Count the kits from the dump's spawn list, not from the section's prose (the BFD
plan said 19 trash kits; the spawns gave 20).

**A boss with no spawn row.** Vanilla summons some bosses (Razorfen Downs' Tuten'kash comes when the
gong is rung), and the pinned dump lacks others (Plaguemaw the Rotting has no `creature` row in
patch 10). Both still get a kit: the exporter accepts an entry with no spawn row as a summoned
creature, and so do a boss's summoned adds (Amnennar's Frost Spectres). Read the map's `gameobject`
rows for the summoning object (the gong, 148917) and note each such boss for the walk's stand-in
(step 5). Also check the left-out list against `pool_creature` (a rare such as Ragglesnout sits in a
pool) and `patch_min` (Lady Falther'ess's row starts at patch 9, later Scourge content). A spawn row
held by a `game_event_creature` row is an event spawn: leave it out, as Scholomance's Lord Blackwood
(the Scourge Invasion). The exporter still writes his row to `generated/spawns/<slug>.json`, unkitted;
say so in the spec section (issue #56). Scholomance's two summoned bosses took two kinds of
stand-in (I56.6): Kirtonos the Herald lands from the air, and AzerothCore's `KirtonosSpawn` point
snaps to no floor, so he is fought on what summons him (the Brazier of the Herald, `gameobject`
175564); Darkmaster Gandling has no vmangos row and no vmangos C++, so his stand-in is AzerothCore's
`creature` row for him (247104). Name the source of each point in the walk entry's `notes`.

**Boss scripts.** The dump holds spells and loot, and EventAI scripts for the creatures that use
them (`creature_ai_events` and `creature_ai_scripts`: Zul'Farrak's Theka, Antu'sul and Zum'rah,
with their health marks), but not the bosses vmangos scripts in C++. Read the EventAI rows first.
Follow a summon spell to the creature it summons in `spell_template`, not to the add the name
suggests: Antu'sul's Minion summons the level-48 Servant of Antu'sul, not the level-39 Sul'lithuz
Broodling that stands near him (I48.3). Read a debuff's effect too: Zul'Farrak's Scarab Plague
cloud is a stat drain, not a damage cloud (I48.2). `dump_facts.py` parses `spell_template`'s
exponent numbers (`-1e17`) since I48.7, so a throwaway reader can reuse its row parser. Confirm a boss's spell ids and health marks against a public `smart_scripts` table such as
AzerothCore's (I47.5: Ironaya's and Archaedas'), and keep the spec section's simplification where
its timers differ. Read each boss's `creature_template` aura too: Baron Rivendare's
Unholy Aura (17467, a party shadow pulse every 2 s) is there, not in any script, and the plan's
sketch missed it (I57.8). vmangos' C++ holds more than its bosses: the Crimson Guardsman's
abilities are in `boss_timmy_the_cruel.cpp`, and the summon points of The Unforgiven and Ramstein
in `instance_stratholme.cpp` (I57.2, I57.5, I57.9). Stratholme's C++ corrected several sketch
guesses (the Thuzadin Acolyte is melee; Maleki's Drain Life is a drain that heals him), so the
export tasks fix the spec section as they go.

**Scripted gates.** A dungeon whose bosses open one another's way keeps that order in its instance
script, not in the dump: read vmangos' `instance_<name>.cpp`, cmangos' `<name>{.h,.cpp}` and
AzerothCore's `instance_<name>.cpp` plus its SmartAI rows, and agree the three. The Temple of
Atal'Hakkar's six balcony defenders each set instance data on death (EventAI "Set Instance Data 5 =
DONE", vmangos `TYPE_PROTECTORS`), which drops the forcefield round Jammal'an and Ogom; Jammal'an's
death (`TYPE_JAMMALAN`) brings Dreamscythe and Weaver down and makes Eranikus attackable; Atal'alarion
and the Avatar gate nothing (issue #52). The gates become the walk's boss order, and an encounter that
gates nothing goes where the walk passes it. A boss the script keeps hidden until a gate opens is not
fought at his spawn row: Dreamscythe and Weaver walk in from about (−455, 132) when Jammal'an dies, so
their node's stand-in is that point (step 5). Current wiki pages describe a dungeon as later patches
left it (the temple's describe 4.0.3: no basement, no gate), so check any page against the scripts
and the dump, never the other way. A throwaway read of the `creature` rows' positions must count each
row's `id2`..`id5` entries as `dump_facts.py`'s spawn table does, or creatures that share rows go
missing from it (the temple's triage tripped on that).

**Loot the exporter skips.** Seasonal rows (`CONDITION_ACTIVE_GAME_EVENT` in the dump's
`conditions`) are dropped by the exporter (`[PROG-031]`, issue #58): check the report's
`Loot event row skipped` list for the new dungeon, and treat any novelty that still exports
(required level 0, item level 1, like the Winter Veil hats were) as a bug. Random-property items are left out by the usual
rule, so a boss whose whole table is such items drops no gear of his own (Revelosh, I47.5); check
the `--loot` output for it before the section promises his drops. Such a boss still gives one item:
the boss loot floor (`[PROG-062]`, issue #50) rolls the dungeon's `boss_loot_floor` table for every
`Boss` kill whose own table gave no Uncommon+ equipment, so name it in step 4. Count the export's
Uncommons before the section names `chest_greens`: Scholomance exports none (73 Rares, 2 Epics),
so its chest and floor are `loot:<prefix>.boss_drops`, every exported Rare, as Shadowfang Keep's
(I56.6). **Wave adds' loot.** Check each wave add's exported table: it must not reach its boss's
one-pick items (`wave_adds_never_carry_their_boss_picks`). vmangos gives Noxxion's Spawn his three
Rares at 80 %; fix a dump row like that with a whole table in `overrides/loot/<slug>.json`, with
`notes` saying why, so `generated/` stays the dump's (issue #51). The file is
`content/base/overrides/loot/<slug>.json` (the loader's path, not under `tools/`). Trash can reach
a boss's picks the same way through a shared world reference: Stratholme's Black Guard Sentry's
world-drop table shares reference 24016 with Ramstein's and reached 20 of his picks, so its
override makes it coin only (I57.8). Check every creature of a boss's waves, not only the adds
the script names. A boss may export no item of his own (Malor the Zealous: two 0.02 % world greens
and world references); say so in the section.

### 2. Export the creatures [I31.8]

1. Add a row to `tools/vmangos-export/dungeons.json`: `slug` (the folder name, `[a-z0-9_]+`),
   `map_id`, and scales starting at the previous dungeon's (`health_scale_bp`, `damage_scale_bp`,
   `armor_scale_bp`). On a shared or split map, add `spawn_bounds`: `[x0, y0, x1, y1]`, or a list
   of 2D and 3D boxes (step 1;
   `tools/vmangos-export/README.md`). Append it: row order is shared-loot placement order, so appending moves no
   existing item.
2. `just export`. The report `tools/vmangos-export/export_report.txt`, "Spawned, no kit, not
   exported", now lists every creature spawned on the map with its entry and name. That is the
   quickest spawn list.
3. Add a kit per creature the spec section uses to `tools/vmangos-export/creature_kits.json`
   (`entry`, `"dungeon": "<slug>"`, `classification` `Elite` for trash and `Boss` for bosses,
   `abilities`, `gambits`). A kit may reuse a shared ability (`ability:creature.*`, such as Curse
   of Weakness or Sleep) with that ability's numbers, even where the section wrote others; note
   the differences in the spec's change log. Give every new ability an entry in
   `tools/vmangos-export/ability_spells.json`: its vanilla `spell` (the visual comes from it), or
   `notes` saying why there is none. Add boss drops that no
   loot table reaches to `tools/vmangos-export/extra_items.txt`.
   **A creature another dungeon already kits** gets no second kit: the exporter allows one kit per
   entry (`src/creatures.rs`, "lists entry N twice"). The new dungeon's packs name that creature's
   id as it is (spec 14 §3.2 "Reused creatures"; the Cathedral uses the Armory's Myrmidon and
   Defender and the Library's Monk and Chaplain, issue #45 D4). It keeps its own dungeon's exporter
   scales, so the new row's scales move only the new creatures. That limits tuning: the Cathedral's
   wipes stayed mostly on the reused Myrmidon packs whatever its scales did, so its difficulty came
   from its own trash and the bosses' tuning auras (step 9). `tools/vmangos-export/tests/kits.rs`
   allows a kitted creature in another dungeon's packs as long as its own dungeon uses it too (I45.5).
   **Many kits** (Razorfen Downs: 16 trash, 6 boss and add kits) split well into a trash task and a
   boss task, each one export (I46.2, I46.3). A vanilla trait several trash share (the Withered
   quilboar's Enrage at 30 %) is one shared `ability:creature.*`, which a later boss reuses (Glutton's
   last frenzy). Uldaman split the same way (18 trash, then 9 boss and 2 statue kits). Give trash
   the rank the dump gives it (`normal` for its scorpids, ambushers and Earthen); don't promote
   them to `elite`. Maraudon (32 kits) split in three: the outer wings' trash (15 kits), the inner
   falls' trash (7), then the 8 bosses and 2 wave adds (I49.4–I49.6). Split the trash by where it
   stands, so each export lands a whole area. The Temple of Atal'Hakkar (36 kits: 18 trash, 15
   bosses, 3 event adds) split in four of nine kits each, a size that fits one session: the rings'
   trash, the inner trash, the first nine bosses, then the last six bosses with the event's adds
   (I52.2–I52.5). Blackrock Depths' two parts (62 kits) took six export tasks, three per part:
   trash, then the bosses in two halves of 6–10 kits (I53.5–I53.8, I53.10, I53.11), each part's
   dungeon task after its last. Blackrock Spire's two parts (64 kits) took seven: LBRS's 38 in
   four trash-and-boss tasks by area (I54.2–I54.5), UBRS's 26 in three (trash, then the bosses
   in two halves, I54.7–I54.9). Trash with few spawns can stay out: LBRS kitted the 29 trash
   entries with five or more spawns and left six out (22 spawns, in rooms whose kitted kin fill
   the packs), and UBRS its two Blackhand Thugs, by the same rule (issue #54 D10). Their spawns
   stay inside the part's boxes and join "Spawned, no kit". **Read the C++ scripts for the
   bosses the dump does not script**: AzerothCore's `boss_*.cpp` corrected several of the Spire's
   spec guesses (Omokk is Frenzy and Knock Away, not War Stomp and Cleave; Wyrmthalak's 51 %
   summon is a Spirestone Warlord and a Smolderthorn Berserker, not two Bloodaxe Veterans), and
   the dump's ranks corrected others (the Rookery's Guardian and Hatcher, the Stadium's
   Dragonspawn and Handler are elite). Dire Maul's three wings (60 kits) took seven export tasks of
   5–11 kits, by wing in ladder order (East 2, West 3, North 2, I55.2–I55.3, I55.5–I55.7,
   I55.9–I55.10), each wing's dungeon task right after its last export, so a wing is whole before
   the next starts. The first export task also wrote all three exporter rows (step 1). Where the
   C++ lives varies by boss: Alzzin is AzerothCore `smart_scripts`, not a `boss_*.cpp`, and North's
   five scripted bosses are only in vmangos' C++ (`instance_dire_maul.cpp`, `boss_gordok_king.cpp`;
   AzerothCore has loot only). Dire Maul added two melee schools to `basic_attacks.json` (frost for
   Hydrospawn, arcane for the prison's elementals). Fix the spec section in the export task, and say so in
   the progress comment so the dungeon task sizes its waves on the real ranks. Shared abilities a later task reuses go in the earlier task's
   progress comment, so the next session does not author a second one. A creature fought only in a fixed event node's waves (the Bloodkeeper, the
   Suppressor) has no pack of its own; `tests/kits.rs` counts it as its dungeon's through the event
   (I52.6). A kit has no `notes` field, so a mechanic taken from AzerothCore rather than the dump
   (Zul'Lor's Cleave) is noted in the boss's gambit list's `notes`. The first task whose loot reaches a new item writes
   `generated/items/<slug>.json`, which may not be the first export task (I49.5's, not I49.4's).
   **A creature melee school with no basic attack.** The exporter maps a creature's melee school
   to a basic attack in `tools/vmangos-export/basic_attacks.json`. Noxxion hits in nature (school
   3), the first kit creature to, so that file gained `"3"` → `ability:creature.nature_melee`, a new
   shared ability (I49.6). Baroness Anastari's shadow melee added school 5,
   `ability:creature.shadow_melee` (I57.7).
   **Stratholme's two parts** (44 kits: Main Gate 23, Service Entrance 21) took six export tasks of
   4–10 kits, three per part, by area (streets, Bastion, Willey and Dathrohan; Gauntlet,
   ziggurats, Slaughterhouse; I57.2–I57.4, I57.6–I57.8). The street undead that stand in both
   parts are kitted once, in the Main Gate's first task, so the Service Entrance's Elders' Square
   packs name them as they are and its own tasks count only its new creatures. Name the shared
   abilities each task adds in its progress comment (I57.6 wrote `banshee_wail`,
   `banshee_curse`, `crypt_scarabs`, `encasing_webs` for I57.7's bosses).
4. `just export` again. That writes `content/base/generated/{creatures,items,loot,spawns}/<slug>.json`
   and the report. `just export-check` must show 0 differences.
5. Pinned counts move with the new kits and items: `tools/vmangos-export/tests/kits.rs` (two
   counts, plus a third in `every_kit_creature_runs_the_gambit_list_named_for_it`) and, in
   `crates/idle-content/tests/content_base.rs`, `every_pack_creature_has_a_vmangos_entry_and_a_display_id`
   (kits), `every_wearable_item_has_a_display_id` (worn items) and `kit_creatures_hold_their_weapons`
   (armed). Add each new term with the issue's task id in the comment. Add a
   `<tag>_creatures_follow_spec_14` test to `content_base.rs` (bosses `Boss` at their levels, trash
   `Elite` in the band), as `sfk_creatures_follow_spec_14` and `bfd_creatures_follow_spec_14` do.

### 3. Abilities, auras, gambits [I31.8]

New files `content/base/abilities/creatures/<slug>.json`, `content/base/auras/<slug>.json` and
`content/base/gambits/<slug>.json`. Each boss gambit list puts its signature ability first and its
basic attack last (spec 13 §3.2), and every boss has two mechanics (spec 13 §7.3; the shared
`ability:creature.heavy_strike` counts). Things to know:

- A boss phase (`on_hp_below_bp`) or an add wake-up (`Inactive` units and `Activate`) is a pack
  `opening_auras` entry, written with the pack in step 4. Opening auras reach only the pack's first
  unit. `Activate` wakes every waiting add at once; there is no per-unit pick (Nandos and VanCleef
  both work that way).
- **A boss that enters when another dies** (the Cathedral's Whitemane after Mograine, I45.5) cannot
  carry the trigger herself: an inactive unit holds no aura (opening auras go to the first unit,
  side-wide `apply_aura` picks skip inactive units). An `on_hp_below_bp` activation on the first boss
  misses too: a blow from above the line straight to 0 fires no trigger, and 21 of 1000 runs hung
  at `combat_max_ticks`. What works: the first boss's opening aura applies a watch aura to the
  party at `OnCombatStart`, whose `OnEnemyDied` trigger (`once`) runs `Activate { on: all_enemies }`
  (those picks include inactive units). Write `inactive_at_start`, not `optional`, so the fight
  cannot end with her standing.
- **A boss that wakes after several deaths** (Pyroguard Emberseer after his four Incarcerators,
  I54.10): a boss sequence cannot open on the Incarcerators, because the validator takes no boss
  pack without a `Boss` unit, so all five are one pack with Emberseer `inactive_at_start`. The
  first Incarcerator's opening aura marks the party with a watch aura
  (`aura:boss.emberseer.watch`); its `on_enemy_died` trigger stacks a hidden counter
  (`aura:boss.emberseer.count`, `max_stacks` 4, `add_stack`), and the counter's `on_stack_max`
  runs `Activate`. Drop any flee from the adds that count: a fled unit fires no death trigger,
  so the boss would sleep through the fight (the Incarcerators' EventAI flight at 15 % went).
- **Once a fight at some health** (Whitemane's sleep and resurrection below 50 %) needs no
  gambit-swap aura: put `self_hp_below_bp` rules first in the boss's gambit list, each ability on a
  cooldown longer than any fight (18000 ticks). A resurrection is an ability on `dead_ally` with
  `Resurrect { hp_bp }`. A boss's self-heal at 25 % is the `on_hp_below_bp` + `TriggerAbility`
  opening aura below.
- **An add wave at a health mark** (Amnennar's Frost Spectres, I46.4): the adds are in the boss's
  pack, `inactive_at_start` and `optional`, and the boss's opening aura's `on_hp_below_bp` trigger
  runs `Activate` on `all_allies` (VanCleef's shape). `optional` means a blow that skips the mark
  leaves them asleep and the fight still ends when the boss dies. Vanilla's two waves (66 % and
  33 %) become one, as `Activate` wakes every waiting add. Archaedas' statues (two Earthen
  Guardians and a Vault Warder, I47.6) are the same shape with mixed ranks in one wave. Test both ways in `<tag>.rs`: the adds
  wake together below the mark, and a fight is won with them asleep.
- **A boss pack of several bosses** (Uldaman's Lost Dwarves: Baelog, Eric and Olaf, I47.6) is one
  pack whose units are all `Boss`-ranked and active from the start; the node is won only when all
  three die, which `<tag>.rs` tests. Each unit still needs two mechanics (spec 13 §7.3, checked
  once the pack exists): Eric and Olaf had one each and gained the shared `heavy_strike`.
- **A once-a-fight buff whose shared ability is short.** The `self_hp_below_bp` rule recasts an
  ability whenever its cooldown ends while the boss stays below the mark. The shared Bloodlust lasts
  15 s on a 45 s cooldown, so Grimlok's own is a fight-long aura on a fight-long cooldown (I47.5).
  A party-wide stun (War Stomp, Ground Tremor) is a party `stunned` aura, and a periodic party hit
  (the Stone Keeper's Sand Storms) is a boss opening aura that fires an ability every few seconds.
- **Boss and pack tasks split.** When the bosses' kits land a task before their packs, the opening
  auras wait for the pack task: an aura no creature or pack uses yet warns (below).
- **A vanilla immunity** that would leave some parties unable to win becomes a damage reduction:
  Theka the Martyr's transform is physical immunity in vanilla and −50 % physical damage taken
  here, so a melee-heavy party can still finish him (I48.3).
- A boss's sleep that his own party-wide hits would break at once (Eranikus' Deep Slumber against
  his Acid Breath) is a `stunned` aura, not the shared `sleep`'s `asleep` (I52.5).
- **No trigger on a unit's own death.** A creature that explodes or casts as it dies (Scholomance's
  Unstable Corpse) loses that part; say so in the spec section (I56.3).
- **Check what a vanilla aura does before naming it.** Marduk's Defiling Aura lowers shadow
  resistance (17697), so `ability:creature.defiling_aura` is a party shadow-damage-taken debuff,
  not a damage pulse (I56.4).
- There is no silence flag: a vanilla silence (Putrid Stench, the Frozen Souls) is a hit plus an
  `interrupt`, `ability:creature.silence`'s shape.
- A buff or effect on another unit of the pack is a gambit, not an opening aura.
- **A healer who stays when the boss dies** (Princess Moira in the Emperor's pack, I53.12):
  `optional` frees only a unit that never woke, so an active `optional` healer holds the fight open
  after her boss falls. Her gambit list's first rule casts `ability:common.flee` when she is the
  last enemy standing (the ability goes in her kit); a fled unit does not hold the field, so the
  boss's death ends the fight whether she lives or not.
- **A cooldown is per ability.** A boss who heals himself at 60 % and again at 40 % (Fineous) needs
  two ability ids (`fineous_holy_light_60`, `_40`), each on its own fight-long cooldown.
- **A periodic party hit with no gambit slot** (Magmus' Gout of Flame): the ability is in no
  gambit, and a hidden opening aura on his pack fires it (`on_tick` every 30 ticks,
  `trigger_ability`). Until the pack task lands, the ability is authored and never cast.
- **Totems have no units** (`Summon` stays unused in content). Flatten each totem into its effect on
  the caster's ability: RFK's Healing Ward is a heal over time on the most wounded ally, a resist
  totem a party aura, Lava Spout a fire hit on one hero. Say so in the spec section.
- There is no "ally with a debuff" selector: a dispel on allies (Charlga's Purity) cleanses the
  caster only.
- A run modifier's own damage ability (RFK's Thorned prick, `ability:modifier.thorns`) goes in
  `content/base/abilities/common.json`, with a reason row in `ability_spells.json` if it has no
  spell.
- A shield that answers each hit (BFD's Lorgus Jett, Lightning Shield) is a self-buff gambit whose
  aura has an `OnDamaged` trigger with a `TriggerAbility` effect. An armor shell, or a frenzy below
  some health, is a boss pack's opening aura (step 4).
- A boss's self-shield or burst that vanilla fires once at some health (the Library's Arcanist
  Doan: Arcane Bubble, then Detonation) is an ability in no gambit, fired by the boss pack's
  opening aura (`on_hp_below_bp`, `TriggerAbility`). A short invulnerability is a self aura with
  `Immune(None)`; making it the ability's aura keeps the aura used.
- `just validate` warns on an unused aura, so author only auras a creature or pack uses. Unused
  creatures are fine.
- Every new ability's icon must exist in the client. `just asset-derive` in step 7 reports any that
  are missing.
- An ability with no client visual (spell visual 0, such as a triggered heal) raises the count the
  `crates/idle-app/src/tables/fx.rs` test pins. Update it and name the new abilities in its comment.

### 4. Dungeon, packs, chest, prelude, modifier [I31.9]

Use `content/base/dungeons/shadowfang_keep/` as the model:

- `content/base/dungeons/<slug>/dungeon.json`: `tier`, `level_range`, `unlock_requires`, both
  factions, zones, `pack_table`, `event_table` (the six shared events), `prelude_events` (the five
  shared plus the dungeon's own), segments with `encounters: false` approaches of 60–120 ticks,
  `encounter_pacing`, `clear_at_node`, `clear_loot`, `boss_loot_floor` (the one-pick pool the chest
  draws its guaranteed item from, `loot:<prefix>.chest_greens` or `.boss_drops`: one group of
  equal-chance Uncommon+ equipment, `[PROG-062]`; the validator and
  `every_dungeon_names_a_boss_loot_floor` refuse a dungeon without it), `clear_xp`/`clear_guild_xp`/`wipe_guild_xp`
  (rising with the tier), `unlocks_modifiers`, `path`, `art`, `interior` and a first `hall_view`
  (step 6). `art` is `Interface/Glues/LoadingScreens/LoadScreen<Name>.blp`, but check the real
  name before writing it with `mpqx` (step 1, "Reading the client"; the manifest lists only the
  screens already in use). SFK's is
  `LoadScreenShadowfangKeep.blp`, not the guessed `LoadScreenShadowfang.blp`; BFD's is
  `LoadScreenBlackfathomDeeps.blp`; RFK's is `LoadScreenRazorfenKraul.blp` (`LoadScreenRazorfen.blp`
  does not exist). `just asset-derive` reports a wrong one as missing.
- `content/base/dungeons/<slug>/packs.json`: trash packs of 2–5 and bosses alone or with 1–3 adds,
  plus the boss packs' `opening_auras` (`aura:boss.<name>.*`, in `content/base/auras/<slug>.json`).
- `content/base/loot/<slug>.json`: `loot:chest.<slug>` (one guaranteed Uncommon, a chance at a
  second, some gold) and its reference table.
- The prelude event in `content/base/events.json` and its run aura in `content/base/auras/run.json`.
- The run modifier in `content/base/modifiers.json` with its aura in
  `content/base/auras/modifiers.json`. Start from an existing modifier's shape: Uldaman's
  Awakened is Bolstering's (`on_ally_died`, a stacking `damage_done` aura), damage only.
- `content/base/pack.json`'s description and the dungeon's paragraph in `content/base/README.md`.

**Fights chained by an event.** A boss pack must hold a boss-ranked creature, and a boss node's
sequence holds 2–3 packs (spec 06 §5.1). So waves of trash between two boss nodes (Zul'Farrak's
pyramid stairs) are a **fixed event node** in `segments`, whose default option fights the waves in
turn, and two boss groups fought back to back with no restore (Nekrum and Sezz'ziz, then Bly's
crew) are one boss node of two packs (`Boss(Sequence)`, `no_restore`). Two traps it found (I48.4):
`content_base.rs`'s v1-events check must leave a dungeon's fixed event out, and
`crates/idle-sim/tests/party_vitals.rs` skips a tick with a `BoonTaken`, because a boon taken
after one chained fight lands on the tick the next starts (Kings raises max HP).

**A vanilla event that summons its boss** (the Temple of Atal'Hakkar's Eternal Flames: Bloodkeepers
and Suppressors in waves, then the Avatar of Hakkar, who has no spawn row) is a fixed event node
whose default option fights the waves in turn, followed by the boss's own node, the boss alone in
his pack (`event:st.eternal_flames`, issue #52). The event node gets a walk `ends` point and the
boss a `bosses` stand-in at the summon point (step 5). Leave out a fail condition the sim cannot
express (a Suppressor reaching the Shade) and say so in the spec section. `content_base.rs`'s
v1-events check must leave the new event out, as Zul'Farrak's.

**An event and then its boss, twice in one part** (Upper Blackrock Spire, I54.10). The Rookery
(`event:ubrs.rookery`: two waves of eggs' guardians, or one swarm) brings Solakar Flamewreath, and
the Stadium (`event:ubrs.stadium`: three waves, or one rush) brings Gyth with Rend on his back.
Each is the temple's shape: the fixed event node, then the boss's node right after it with an
`encounters: false` approach of a few ticks, and a `bosses` stand-in for the summoned boss (Father
Flame for Solakar, the Stadium floor for Gyth) plus an `ends` point at the event. Vanilla's "Gyth
drops Rend at 20 %" is Gyth's death: `boss: ["pack:ubrs.gyth", "pack:ubrs.rend"]`, a sequence
with Rend on foot. Size the waves on the dump's ranks, not the spec's guess (the Rookery's and
the Stadium's adds are elite). A boss whose adds spawn on her death (Smolderweb's Spiderlings)
gets them as a 50 % wave (`inactive_at_start`, `optional`), since adds after the boss would hold
the fight open. A boss sequence's node is placed at its first pack's spawn, so Gizrul (no spawn
row, after Halycon) needs no stand-in. A boss's after-death adds may be fewer than vanilla's:
vmangos sends five Black Guard Sentries when Ramstein dies; the Service Entrance keeps the plan's
four as a 25 % wave with a tuning aura when they wake (I57.9). An awake `optional` add still holds
the field (`holds_field` in `death.rs`), so the party has to kill a woken wave; spec 14's wording
reads wider than the code, and no dungeon's test covers the awake case.

**A vanilla gate of several bosses** fought one at a time (the temple's six balcony defenders) can
be one boss node of up to three packs with no restore (Zul'Farrak's shape) or one boss node per
boss. The owner chose one node each for the defenders (issue #52 D3 (b)): each alone in his pack,
the party restoring between them as between any boss nodes, in the ring order the walk passes
them. That made twelve boss nodes and one event node, the most yet; the run grew to about 9750
ticks at p50, and Maraudon's pacing still held the trash fights in band. Bosses vanilla fights
together (Jammal'an and Ogom, Dreamscythe and Weaver, Morphaz and Hazzas) are packs of two `Boss`
units, the Lost Dwarves' shape.

**A random boss** (Blackrock Depths' Ring of Law: High Justice Grimstone sends one of six
champions, I53.9) is a fixed event node whose options each have an outcome per champion, of equal
`weight`: "Face the arena" fights `pack:brdd.arena_beasts` and then one champion's own pack
(`pack:brdd.<champion>`), "Rush the arena" one fight of the champion and three beasts
(`pack:brdd.rush_<champion>`). The outcome table is the random draw; there is no new primitive.
Every champion must be reachable over seeds (`brdd.rs` counts them), the boss loot floor
(`[PROG-062]`) pays on a champion killed inside the event, and the walk needs an `ends` point at
the arena. The split does not cut an encounter-free approach to an event node, so a long approach
needs a trash segment before it (`arena_stairs`).

**Paired bosses in sequence** (the Seven: Anger'rel and Seeth'rel, Dope'rel and Gloom'rel,
Vile'rel and Hate'rel, then Doom'rel alone, I53.12) are one boss node whose `boss` is a list of
three packs of two `Boss` units, fought with no restore between (Zul'Farrak's sequence with the
Lost Dwarves' packs). A sequence holds at most three packs, so Doom'rel is the next node. Plugger then Phalanx is the same shape with one
boss per pack. Every zone's `pack_table` weights must sum to 100 (`[V1-004]`,
`v1_dungeons_follow_spec_13`): spec 14 §15.2's tables summed to 110 in two zones, so check the
section's tables before writing them.

The data-driven tests then cover the dungeon (`crates/idle-content/tests/content_base.rs`: the
chain, prelude, chest, modifier and level-cap rules, `[DGN-002]`–`[DGN-004]`). Add a
`crates/idle-sim/src/run/tests/<tag>.rs` with the dungeon's structural checks (boss order, the clear
node, the modifier unlocked on the first clear) as `sfk.rs` does, and register it in
`crates/idle-sim/src/run/tests.rs`. `crates/idle-sim/tests/golden.rs` fails until the dungeon has a
clear golden and a wipe golden (`[DGN-005]`), so record them in the same commit (step 9 gives the
commands; tuning moves them later). If no ladder seed clears yet (the Library's first scales gave
1.9 % fresh clears), rough-tune the scales here until one does, rather than blocking the task: the
owner's standing answer on issue #43 is "just get it working", real balance later. Check it plays headless:

```bash
cargo run -p idle-headless -- run --seed 1 --dungeon dungeon:<slug>
just simulate dungeon:<slug> fresh_min_level 1000     # completes; no tuning yet
```

### 5. The walk [I31.9]

1. Add an entry to `tools/path-author/dungeons.json` (fields: `tools/path-author/README.md`,
   "`dungeons.json`"). `entrance` and `entrance_source` come from the dump's `areatrigger_teleport`
   row whose target map is the dungeon (`target_map` = the map id; the row's `target_position_*`
   is the entrance, its name reads "<Dungeon> - Entrance"). `entrance_trigger` is that row's id
   (SFK: 145). `aliases` is optional, and each must be unique across every entry: a split part's
   bare "upper" or "lower" clashes with the other split map's (`path-author`'s
   `every_content_dungeon_has_an_entry_and_its_trigger`, which only `just check-wenilla` runs,
   caught Upper Blackrock Spire's "upper" against the Upper City's), so name them `upper_spire`.
   Add `ends` or `bosses` only for a boss with no spawn.
2. `just path-author` (needs the client, a release build; check `df -h /mnt/c` and that the target
   is warm). It may split a long approach in `dungeon.json` (accept it) and writes
   `content/base/dungeons/<slug>/path.json` and `tools/path-author/reports/<slug>.md`.
3. If a segment cannot be reached, the walk needs `links` in its `dungeons.json` entry: off-mesh
   pairs for a doorway or a stair step the nav grid misses (SFK needed two). Find them with a
   throwaway reachability probe; don't commit the probe.
   **Water.** The walker never stands under water, and the nav grid's 0.6-yard erosion closes
   narrow wet passages. BFD needed a link across a 16.6-yard water channel (to Lady Sarevess's
   side) and one through a 2-yard doorway (into the Moonshrine). A boss that spawns on a pool floor
   with no open surface above him (Old Serra'kis) gets a `bosses` stand-in on the nearest reachable
   dry floor (a ledge 20 yards away), and the spec section says he is fought from there.
   **A boss with no spawn row** (step 1) gets a `bosses` stand-in too. Put it on what summons him
   when there is one (Tuten'kash's node is the Gong's `gameobject` point), else on a floor point a
   real spawn proves reachable in the room the spec names (Plaguemaw's is a Roach's spawn on the
   lower halls' floor). Write both points into the spec section; the owner checks them in the
   client. Razorfen Downs' climb from z 23 to 55 round the bone spiral needed no `links`, and neither
   did Uldaman's caves and dig sites: 19 segments, 2814 ticks (I47.6).
   **Outdoors.** Zul'Farrak's walk on open terrain needed no `links` either: 4 tiles with 59 WMO
   placements made a 1.5 M-node grid, the pyramid top (z 48) and the temple top (z 53) were on it,
   and the walk came out at 19 segments, 3132 ticks, the longest yet (I48.4). `ends` names any
   point a segment must end at, not only an exit: a fixed event node's (`pyramid_top`, at Sergeant
   Bly's cages). A pair of bosses who walk down to the party (Nekrum and Sezz'ziz) get a `bosses`
   stand-in where they arrive (the stairs' foot, the nearest dump spawn on the floor below).
   **A cavern of many pieces.** Maraudon's nav grid broke the caverns into many unjoined pieces,
   and its walk needed six `links` and four `bosses` stand-ins (I49.7; the entry's `notes` in
   `tools/path-author/dungeons.json` say what each is): a 15-yard seam between wings that vanilla
   crosses by a one-way drop, a 1-yard seam, a 38-yard swim, the 27-yard waterfall drop into the
   falls, a 42-yard drop and a 36-yard climb to the lake's surface. A one-way drop is still a link
   in the walk's direction. A boss on a one-node island (Celebras), on a ledge reached only by long
   drops (Landslide), under a lake (Rotgrip, z −200) or on an island no floor reaches (Theradras)
   is fought from the nearest reachable floor or water surface; write each in the spec section as
   "no clear arena" for the owner's look in the client. The walk came to 22 segments, about 6160
   ticks, twice Zul'Farrak's.
   **Many levels, joined by stairs.** The Temple of Atal'Hakkar's six levels (z −54 to −190: the
   balconies, the entrance landing, the lower ring, the pit, the middle level) needed no `links`:
   its WMO's stairs and ramps were all on the nav grid. It needed two `bosses` stand-ins, for
   bosses no spawn row places: Dreamscythe and Weaver's walk-in point after Jammal'an's gate
   (`dragon_walk`, step 1 "Scripted gates") and the Avatar's summon point (`avatar_altar`), plus an
   `ends` point for the flames event node; 27 segments, 5934 ticks (I52.6). Try the walk with no
   links first.
   **Two parts from one portal.** Blackrock Depths' two walks start at the same portal and needed
   no `links` (I53.9, I53.12): the grid walks the Shadowforge Lock's bridge level (z −46) from the
   Ring of Law's upper level to the West Garrison. The Upper City's entrance segment crosses the
   Detention Block's East Garrison with `encounters: false`, and it needed an `ends` point past the
   bridge, or its first trash arenas stood on the Detention Block's side of the Lock. Read the
   report's arenas against the line, not only the segment count. `--orders` picks among the orders
   the scripted gates allow; the Upper City kept rank 2 of 362 880 (28 yards longer) to keep the
   spec's order (`[DGN-078]`). Each part came out at 20 segments (3664 and 3213 ticks).
   **Doors.** Blackrock Spire's walks crossed every door with no `links` (I54.6, I54.10): the
   Dragonspine Door and Emberseer's two doors are `gameobject`s, which the nav grid built from the
   WMO does not hold, so the walk passes them as open. UBRS's walk climbs from the shared portal
   (z 50) through LBRS's lower halls, so its first segment has an `ends` point past the Dragonspine
   Door (`portal_to_dragonspine`), or its first trash arenas stand in LBRS's box; LBRS's walk
   stays under UBRS's boxes (its top, z 90.7) with no `ends` at all. Read each door's
   `gameobject` point from the dump and put it in the spec section, so the owner can check in the
   client that the walk goes through it. LBRS: the sketch's order tied for the shortest of
   `--orders`' 720 (18 segments, 4313 ticks); UBRS: the shortest of 120, within AzerothCore's
   `instance_blackrock_spire.cpp` gates (16 segments, 2063 ticks).
   **Three wings in one interior** (Dire Maul, I55.4, I55.8, I55.11). The nav grid is built from
   the whole shared WMO, so nothing stops a walk crossing into another wing's rooms: read every
   waypoint in `tools/path-author/reports/<slug>.md` against the wing's box (East's highest
   waypoint is its entrance, y −153.9, inside y ≤ −145) and write that in the entry's `notes`.
   Dire Maul's courtyards are open sky below z 0, which the grid did not link before issue #55
   (headroom wrapped negative; East's entrance reached 3274 nodes and no boss), so path-author
   gained the opt-in `open_sky_below_zero` (a one-time tool change; on for every walk it would
   have moved Maraudon's), set for each Dire Maul wing. Pools and steps the grid drops down but
   cannot climb still need help: Hydrospawn is fought from a `bosses` stand-in beside his pool,
   and one `links` pair climbs the 1.3-yard step round Immol'thar's floor. North's proportional
   cuts never settled (each run moved a trash/approach hand-over by 10–30 ticks), so six `ends`
   pin those cuts on waypoints of the first walk. `--orders` picked East's order (3237 against the
   sketch's 3867 yards); West and North kept the plan's, which were already the shortest that
   keep the final boss last. 12, 12 and 14 segments (3902, 2990 and 2122 ticks).
   **Four floors on a tiled map** (Scholomance, I56.6). `SchoolofNecromancy.wdt` is tiled, but its
   four middle tiles all place one WMO (`ruinedkeep_crypt_instance.wmo`), so `interior` names that
   WMO, as a one-WMO map's. The walk goes down from the door (z 137) through four floors to the
   Ossuary (z 75) with no `links` and no `open_sky_below_zero`; sixteen `ends` pin the trash cuts
   on the first walk's waypoints, as North's, so the cuts settle. **Gates in `--orders`.** The tool
   knows one rule, the last boss last; it does not know a gate such as Jandice before Kirtonos (her
   Blood of Innocents summons him). It prints the plan's own order with its rank, so put the gated
   candidate in as the plan's order and compare: every order shorter than Scholomance's chosen one
   (3438 yards, rank 1339 of 39 916 800) put Kirtonos first. Write the rank and the gate in the
   entry's `notes` and the spec section. 28 segments, 4110 ticks.
   **A city under open sky, a portal each** (Stratholme, I57.5, I57.9). Both parts load every
   tile of the map (a 1.3–1.5 M-node grid, 2 s) and neither walk needed `links` or
   `open_sky_below_zero`. Three bosses have no spawn row; each stand-in is vmangos' own point (The
   Unforgiven's and Ramstein's from `instance_stratholme.cpp`, Timmy's from
   `boss_timmy_the_cruel.cpp`), named in the entry's `notes`. The walks share the scene, so read
   every waypoint against the part's boxes, as Dire Maul's, and list the doors the walk passes
   (`gameobject`s, passed as open) in the notes and the spec section. Where the gates fix most of
   the order, `--orders`' shortest may already keep them (the Service Entrance's rank 1 of 120);
   both parts took the shortest over the plan's rank 2 (12–14 yards longer) and rewrote the
   `[DGN-…]` order line. `ends` pin the trash cuts (8 and 7); the Service Entrance needed one more
   trash segment (`square_gate`) so Elders' Square has trash after Barthilas. 16 segments, 1981
   ticks, and 14, 1415: short walks, so pacing came down (Main Gate 90–170, Service Entrance
   60–110) to keep about 8.5 trash fights a run.
4. Copy each segment's `length_ticks at speed` from the report into `dungeon.json` and re-run until
   `just path-author-check` is clean. path-author may also split a boss's approach in two (RFK's
   Aggem and Agathelos: 17 segments in all; Uldaman's two longest passages).
   **The exit leg.** With no exit named, the tool walks a short leg on from the final boss. If the
   arena is too small for one (RFK's Charlga on her terrace: no reachable node on the ring with a
   clear line), name the exit in `ends` (`"exit": [x, y, z]`), a point found with a throwaway
   probe of the floor around the boss.
5. The built walk replaces step 4's sketch, so check `encounter_pacing` again. BFD's fight
   segments came out at 2552 ticks against the sketch's 1660, and pacing went from 110–240 to
   190–380 to keep the trash fights per run in band (the `<tag>.rs` test). Zul'Farrak's longer walk took
   Uldaman's 130–250 to 10.9 fights; 150–290 brought it back. An event node that rolls trash on its
   way (the pyramid descent) adds fights the pacing does not count: full Zul'Farrak runs fight 11–13,
   a known miss (spec 14 §12.5). The Temple's flames event fights its two waves on top of the
   walk's 8.98 trash fights, so its simulate report reads 11 a run while `st.rs` pins the walk's
   count in band (I52.8): read which number a band is about. Maraudon's 22 segments fought about 11.4 trash packs a run at
   pacing 300–560 (I49.9), and `mar.rs` pins the band as built (10.5–12.5), with the miss recorded
   in spec 14 §13.5. The new lengths change
   every run of the dungeon, so re-pick the clear and wipe goldens from a fresh sweep; `just
   golden-update` alone may leave a "clear" golden that now wipes.

The owner may later record a walk by hand (`just record`, `just path-author-recorded <slug>`,
README "Recording a path").

### 6. The hall view [I31.9]

`hall_view` in `dungeon.json` is the dungeon's outside on the world map, behind the hall. Take the
exterior WMO (on the continent's map; for a one-WMO dungeon, the root WMO in the interior's folder
that the WDT's `MWMO` does not name, step 1) and put the camera near the outside entrance (the exit point
of the dungeon's own `areatrigger_teleport`), looking at the gate. Use the previous dungeon's
`pos_milli`/`look_at_milli` as a model. Write in `source.notes` that it is a first guess. The owner
frames it with `just hall-view <slug>` (`tools/path-author/README.md`, "Framing a hall view").
The parts of a split map share one outside: Blackrock Depths' Upper City copies the Detention
Block's `interior`, `art` and `hall_view` (`[DGN-072]`), so there is one view to frame.

### 7. Assets [I31.10]

```bash
just asset-derive            # rewrites tools/asset-manifest/files.txt and preload.txt
just asset-derive-check
just asset-export            # data/client in the main checkout (not in git)
just asset-export-check
```

`asset-derive` reads every dungeon's `interior`, `hall_view` and `art` from content, so it needs no
list. On a tiled map it takes every tile of the map, so a shared map brings all its dungeons'
buildings along (the Library: all four wings, +1221 files, 802 MiB exported). That is how the
renderer loads a map; do not trim it. An outdoor map brings its whole city too: Zul'Farrak added
709 files, and the export passed 1 GiB (16 881 files, 1006 MiB, I48.5). Blackrock Depths' two
parts added 1350 files (the shared interior is listed once), 307 of them `stormwind.wmo`'s, which
one of the hall view's map-0 tiles places (I53.13): a tile brings every WMO it names. It notes absent client files. An absent name the new dungeon's content wrote (`art`, a WMO,
an icon) is a typo to fix; older absent ones are known. An absent texture that comes from the
dungeon's own vanilla data is not a typo: BFD added three, a creature display's skins (2890) and an
item display's sleeve (25801). Name them in the commit (Scholomance: one, item display 24760's
sleeve). Stratholme's 20 tiles added 476 files (22 312 in all, 1557 MiB), one
absent: a citizen's body texture, `humanmalecitizenlow.blp` (display 10458). Read the display id
from `asset-derive`'s note, not from the export task's guess (I57.2 said 10478). **Export from the
branch's list.** `just asset-export` reads `files.txt` in the main checkout, which stays old
until the merge, so a task's `data/client` export passes the worktree's lists
(`--manifest`, `--preload`), or the app tests miss the new map (I57.10). **Stale release tools.** The `just` recipes `cargo run --release` the tools, which
rebuilds them, but a worktree's `target/` is cold, so a task may run the binary straight from the
main checkout's `target/release` to skip a long build. That binary can predate its source: main's
`path-author` lacked `open_sky_below_zero`, and its `asset-manifest` was days old, when Scholomance's
tasks ran (I56.6, I56.7). Before running one that way, compare its date with the last commit to its
crate, and rebuild it on main (`cargo build --release -p <tool>`) if it is older. Run `just check-wenilla` after this step: the wenilla examples and
`crates/idle-render-wenilla/tests/client_tables.rs` look the new map up in the client.

### 8. The per-dungeon places that stay on purpose [I31.10]

These name dungeons by design. Add the new one to each:

- `crates/idle-app/scripts/check.json`, `whole.json` and `varied.json`: three `StartRun` blocks for
  the new dungeon after the previous one's. Since issue #42 the scripts farm as a player does (two
  Ragefire Chasm runs, three of each other dungeon, a wipe allowed): randoms are one tank, one healer
  and DPS, and that party cannot clear straight through on the starting levels. Their seeds must hold
  a clear of every dungeon among its runs (a start the lock refuses fails the script); if one no
  longer does, sweep for a seed that does (5 of seeds 1-100 did for six dungeons) and update the seed notes in `crates/idle-app/README.md` and the doc
  comments in `crates/idle-app/src/script.rs`. `check.rs` and `whole.rs` count runs from the script.
  Pick `varied`'s seed after balance (step 9); no test runs it. Its random parties may find no
  seed that clears all: then take the first seed that runs the script to its end and say so in the
  docs (issue #42: 45, the one in 1–100, clears five and wipes its three RFK runs).
  A dungeon well above the script hero's level (the Library's floor is 33) runs with
  `"guild_members": []`: randoms clamp to the dungeon's floor, so the party arrives at its level.
  If no seed clears the new dungeon before balance (seed 43 wiped all its Cathedral runs at the
  first scales), let `tests/app/whole.rs` accept a wiped last dungeon for that task only, note it
  on the balance task, and put `assert_eq!(cleared.len(), dungeons.len())` back once the tune
  lets the seed clear (I45.6, I45.7). A hard dungeon may need more runs, not a new seed: Razorfen
  Downs' level-34 randoms clear about one run in three, and seed 43 wiped ten and cleared the
  eleventh, so the scripts give it eleven runs (I46.6). Uldaman went the same way: seed 43 cleared
  its third run before balance and its fifth after, so the scripts give it five (I47.7, I47.8).
  Zul'Farrak's three runs were enough (seed 43 cleared its first). Maraudon's three were enough too (seed 43 wipes the first, at the
  Thessala Hydras, and clears the second, I49.8). `whole`'s 8 h offline step farms the newest
  dungeon, so it wiped every one of its 151 Maraudon runs before balance; that is the tune's to
  read, not a script fault (Zul'Farrak's I48.5 did the same). The Temple of Atal'Hakkar's three
  were enough as well: seed 43 clears it on the first (51 runs in all, I52.7). Adding a dungeon
  changes how the earlier runs draw, so read the whole script's outcomes again, not only the new
  dungeon's (Maraudon's went from wipe, clear to clear, wipe, clear).
  Blackrock Depths' two parts are two dungeons here too, three runs each (seed 43: the Detention
  Block clears its first and third, the Upper City only its second, I53.13); a tune moves those
  outcomes, so the balance task re-probes them, a part with one clear first.
  Blackrock Spire kept seed 43 with four LBRS runs (it clears the fourth) and five UBRS runs (the
  fifth), 66 runs in all, and every dungeon cleared, so `whole.rs` kept its full assert (I54.11).
  Probe how many a seed needs before sweeping for another; `check.rs` and `whole.rs` count from the
  script, but the seed notes in `whole.rs`, `script.rs` and the README name the run counts.
- `crates/idle-app/src/scene/mod.rs`'s `the_paths_are_read_and_a_bad_one_is_reported` expects one
  failure per dungeon, capped at the panel's `FAILED_PATHS_KEPT` (8, `crates/idle-app/src/render.rs`);
  the ninth dungeon is where the cap started to show (I45.5).
- `crates/idle-app/tests/app/hall.rs`: the lock line ("clear <previous> first") and the modifier
  table row.
- `crates/idle-app/scripts/career.json` and the `justfile` `smoke` recipe's career grep end at the
  Deadmines. Move them only if the plan says to. Its seed still has to clear the Deadmines when the
  XP curve moves (issue #43: seed 4 stalled, 21 clears; update the note in `crates/idle-app/README.md`).

### 9. Balance, goldens, career [I31.11]

1. Reports for the presets the previous dungeon has, 10 000 runs each:
   ```bash
   just simulate dungeon:<slug> fresh_min_level
   just simulate dungeon:<slug> geared_bracket_max
   just simulate dungeon:<slug> standard_comp     # and the other presets DM/SFK have reports for
   ```
   They land in `balance/reports/<date>-<slug>-<preset>.json`. Tune the scales in
   `tools/vmangos-export/dungeons.json` first (then `just export`), then per-boss hidden
   `aura:boss.<name>.tuning` opening auras in `content/base/auras/<slug>.json` for any boss that
   takes too many of the wipes. Keep going until spec 14's bands hold. `--dump-runs FILE` shows
   which comp wipes where.
   In a tuning aura, raise creature damage with a `damage_done` modifier: an `attack_power`
   multiplier barely moves creature melee (the Cathedral, I45.7: Fairbanks health +80 % / damage
   done +100 %, Mograine +100 % / +200 %). A boss that starts inactive (Whitemane) holds no opening
   aura, so it cannot carry one. Compare the bosses' exported health with the previous dungeon's
   (Fairbanks 5.8k and Mograine 5.6k against Herod's 12.8k) before deciding the scales are the
   problem. A boss the parties rarely reach (Fairbanks in fresh runs) moves the wipes little
   however it is tuned. Watch for fights that reach `combat_max_ticks` (12000) in the reports: no
   target covers them, so note any in the spec section.

   **Balance gear past the top tier.** If the dungeon's max less `level_jitter` is above
   `bracket_blue`'s top tier, add a tier with no cap raise: append the items to
   `tools/vmangos-export/extra_items.txt` (`<entry> ragefire_chasm  # <name>: bracket_blue l<N>`,
   which exports them into `content/base/generated/items/ragefire_chasm.json`) and list them in
   the tier in `content/base/tuning/gear_presets.json`. Use only items of the new tier's required
   levels (BFD's tier 27: 26–27). Lower tiers' parties also wear the best item they can, so a
   lower-level Rare changes their kits: BFD's level 21–23 drops made level-25 parties strong enough
   that the Holy Priest never cast Power Word: Shield, and `every_kit_ability_is_used_at_level_25`
   failed. Take only items some spec wears: `bracket_blue_dresses_every_spec_at_each_dungeons_max`
   (`crates/idle-sim/src/harness/tests.rs`) fails on a tier item nobody equips (RFK's level-32 tier
   dropped 15 such Rares; Uldaman's level-46 tier dropped 65 of 91 candidates, I47.8; Zul'Farrak's level-47 tier kept 9 of 18, I48.6). The new items move `every_wearable_item_has_a_display_id`'s count and
   need `just asset-derive` again (their textures and icons).

   **The career farms the new dungeon early.** After the clear unlocks it, the career player runs
   it from hero level ~18, so its scales set `career_level_25` too. RFK's health 13000 / damage 27000
   met the fresh band but put level 25 at 12.18 h; lower health and more damage (11000 / 28500)
   kept the fresh band and brought it to 11.35 h. Run `just career` while tuning, not after.

   **Check the trash band, not only the clear rate.** A wide band (Uldaman's 35–47) is easy to
   hit on fresh clears with low health and high damage: I47.6's 9000 / 18000 gave 26.9 % fresh
   clears but a trash p50 of 96 ticks, under the 120 floor. More health and less damage
   (13500 / 15000, I47.8) held 33.4 % with trash at 128. Read `_trash_fight` while tuning.

   **Bounds the scales cannot cross.** Lower health helps the career, but the Library below about
   8000 health let a fresh party with no healer clear more often than a standard one, failing
   `healer_matters`; where both cannot hold, move `xp_to_next` (step 0, item 4). In a two-boss
   dungeon the first boss can take nearly all the wipes (Loksey and his hounds: 93 %), so check
   the wipe spread by boss in the report before tuning the last one. In a one-boss dungeon (the
   Armory: Herod alone) the boss takes most wipes and `target:wipe_spread` can only be met by
   spreading difficulty into the trash; the geared preset usually wipes under 1 % and the check
   skips. **Healer relevance against the career.** The Armory met its fresh band but missed
   `healer_matters` (no-healer within 87 bp of standard); every tune that made a healer count
   (harder trash, Herod at 70 % attack power, more Herod health) slowed `career_level_25`/`_30`/`_35`
   out of band, because the career farms the new dungeon with level-20 heroes. Keep the career band
   and record the miss in the spec section as a known miss, as I44.6 did (Razorfen Downs too:
   `healer_matters` 283 bp; higher health / lower damage brought it near 2000 but pushed the fresh
   clear rate and `tank_matters` out, I46.6).

   **A long walk slows the career.** The career farms the newest dungeon it can clear, so a
   dungeon with a long walk lowers XP per tick at its levels: Razorfen Downs' 2259-tick walk, three
   times the Cathedral's, gave about 35 XP a tick against the Cathedral's 55, and `career_level_40`
   slipped out of band. With the dungeon's own bands met, ease `xp_to_next` over the levels it is
   farmed at, on a ramp that keeps the table strictly increasing (I46.6: levels 33–36 −3 to −12 %,
   37–44 −15 %), and log it in spec 12. Goldens whose heroes never level that far move by content
   hash only. A long walk does not always need that: Uldaman's 2814 ticks, the longest yet, left the
   career in band with no `xp_to_next` change (cap 50 at 101 h p50, I47.8), so run
   `just career` before easing anything. **The wipe rate at the career's levels counts too.**
   Zul'Farrak's walk was longer still, but what slowed the career was that the career reaches it
   right after Uldaman's first clear (about 22 h, heroes near level 30) and wipes about 40 % of
   those runs: `career_level_35` went to 39.1 h. `xp_to_next` 30–34 −18 % brought it to 36.4 h
   (−8 % was not enough; I48.6). **The longest walk with a cap raise** (Maraudon, I49.9) did both:
   the career reaches it from Zul'Farrak's first clear (26.7 h, heroes near level 29), and its
   6166-tick walk pays about half Zul'Farrak's XP per tick, so every row from `career_level_35` on
   slipped (35 at 44 h, 50 at 134 h, 5 % of seeds at the cap). Tuning Maraudon barely moved it, so
   `xp_to_next` came down across the whole stretch it is farmed: 30–34 ×0.70, 35–44 ×0.60, 45–54
   ×0.58, and 26–29 on a straight ramp from level 25 to the new 30 so the table still rises (the
   validator stops on a step down). That put the cap at 115.6 h p50 (99.5 % of seeds). When the new
   dungeon's walk is far longer than the last, run `just career` before the dungeon tune, and
   expect `xp_to_next` to move from the previous dungeon's levels to the cap, not only the new
   levels. **A dungeon can make the career too fast, too.** The Temple of Atal'Hakkar (I52.8)
   is reached from Maraudon's first clear (about 40 h, heroes near level 39), and its level 45–55
   elites pay far more XP per tick than Maraudon's long walk, so level 45 came at 55.7 h (band
   58–80) and the cap at 85 h (band 110–150). Its own bands held, so `xp_to_next` went up instead:
   40–44 ×1.6, 45–49 ×1.7, 50–54 ×1.79, which put the cap at 115 h. The fix is the same table in
   the other direction; keep it strictly rising into the levels above. A new `bracket_blue` tier
   (step 9's "Balance gear") also re-dresses the previous dungeon's geared parties when their
   level reaches the new tier's lowest items (Maraudon's level-51 heroes wore the temple tier's
   51s): re-run that dungeon's geared reports. The temple's tier kept 58 of 222 candidates, none
   of the temple's own drops. **A split map unlocks its harder part early.** The career player
   always starts the highest-tier open dungeon (spec 12), so after the Detention Block's first clear
   (about 45 h) it farms the Upper City (54–59) with heroes near level 40, and wipes most runs:
   `career_level_40`, `_45` and `_50` came in at 57.8, 87.6 and 116.8 h, out of band, while level
   55 (134.6 h) and the cap (154.5 h) held (I53.14). Halving `xp_to_next` 40–54 moved level 45 by
   about an hour, so the curve is not the lever; a player that steps down a tier after wipes would
   be a spec 12 change, the owner's call. The misses are recorded in spec 14 §16.5. The curve
   still moved: the temple's ×1.6–1.79 for 40–54 had left a near-flat step into 55, so 40–54
   became a geometric ramp (375 000 to 640 000, strictly rising, which the validator requires) and
   55–59 ×0.6. Expect the same when a later map is split: plan the career misses as recordable, and
   run `just career` with enough hours (220 for cap 60). Blackrock Spire, the next split, did as
   that said (I54.12): the career first clears LBRS at 116.2 h p50 and UBRS
   at 136.0 h, and reaches the cap at 154.6 h; its parts' levels (53–60) sit above the missed rows,
   so 40–50 kept issue #53's misses and nothing new slipped. With no cap raise the career rows did
   not move and `xp_to_next` was left alone (issue #54 D9: retune only on a miss). The 59
   `bracket_blue` tier is two items (Timbermaw Brawlers, Golden Mantle of the Dawn): required level
   59 holds only six Rares in the dump, all reputation rewards, and no spec wears the other four.
   At the top of the ladder, expect `bracket_blue` tiers to be thin and the rough tune from the
   dungeon task to hold: no scale or aura moved in I54.12. **Three wings past the last tier**
   (Dire Maul, I55.13) did the same to the career: it reaches East right after UBRS's first clear
   and first clears East, West and North at 136.2, 138.6 and 139.7 h p50; the cap came at 159.5 h,
   in band, and `xp_to_next` stayed as it was. The wings' own tune held too, save North's trash
   p50 (252 over 250, fixed by the scales). The run-duration bands had to be measured
   (East 4000–7000, West 3000–6000, North 2000–5000), since the plan's 6000–9000 guess was long.
   The level-57 `bracket_blue` tier kept 46 of 233 candidates and outwore five of the 58 tier,
   which left the set. An item that was only in the pack through `extra_items.txt` then goes back
   to its own dungeon's `generated/items/<slug>.json` (Dal'Rend's Sacred Charge to UBRS's). Re-run
   the geared reports of every dungeon whose parties wore the changed items (the Upper City and
   both Spire parts). The app's seed 43 cleared East only on its twelfth run, so the scripts kept
   twelve East runs (step 8). **A party-wide aura on the last boss** (Stratholme's Service
   Entrance, I57.11): Rivendare's Unholy Aura hits the whole party every 2 s all fight, so the fight
   is a damage race and a four-DPS party out-races a tanked, healed one. `healer_matters` (371)
   and `tank_matters` (−1859) missed while every fresh and geared row passed; reshaping his fight
   is later balance work, so both are recorded known misses (spec 14 §24.5). Read the wipe spread
   by boss (Rivendare took 84 % of the standard comp's wipes) before tuning the dungeon's scales
   for a miss one fight causes. The career reached both parts with no `xp_to_next` change (first
   clears at about 141 and 143 h p50). `fresh_dps_parity` has grown at
   each dungeon (RFK 1097, Library 1705, Rogue 35 % of the damage): that is class scaling, not the
   dungeon's, and is left for a real balance pass. Never test a party that obviously cannot win
   (level-18 heroes in a level-33 dungeon); a wipe golden uses the dungeon's own floor, such as the
   ladder's run with five level-33 randoms (`sml_seed106_party33`).
2. Add the dungeon's rows to `balance/targets.json` (`target:<tag>_fresh_clear`, `_run_duration`,
   `_trash_fight`; the `*` rows cover the rest). Write the run-duration band from the measured
   p50 into the spec-14 section. Add the same bands to the targets test in
   `crates/idle-headless/tests/simulate.rs`.
3. Goldens: one clear and one wipe, `crates/idle-sim/tests/golden/<tag>_seed<N>.json`. Record them
   with `idle-headless run --seed N --script <file> --name <tag>_seed<N>`, the run playing the ladder
   to the new dungeon. Take the first seeds that clear and wipe, as task 5.3.2 did. Past the
   Library no ladder seed clears with the ladder's level-18 hero, so the Armory's goldens send random
   parties (no guild member) through the Library, up to three runs, then into the new dungeon
   (`sma_seed1958`, `sma_seed106_party35`). Check each golden's **last** run is the outcome it is
   pinned as: `sml_seed106`'s replay stopped mid-Library, so its "cleared" was the RFK run's, and it
   became `sml_seed1958` (I44.6). A golden that retries the new dungeon until one run clears
   (`smc_seed1958`) must place each retry's `StartRun` at the previous run's `RunFinished` tick,
   read from a replay, not at fixed ticks: after a tune the runs change length, a fixed-tick
   `StartRun` lands inside a run and is dropped, and the golden stops early with the wrong outcome.
   Re-check its last run after `just golden-update` (I45.7 rebuilt it; the ninth attempt clears).
   A golden's `ticks` budget that ends inside a run records that run as "cleared": end a wipe
   golden that is a prefix of a retry golden after the wipe's `RunFinished` (`uld_seed1958_party35`,
   I47.8).
   A tune moves which retry clears: Maraudon's goldens were picked in I49.7 (first run clears,
   second wipes) and re-picked after I49.9's tune from the same Zul'Farrak start
   (`mar_seed1958_party42` the first run, a wipe; `mar_seed1958` the fourth, the first clear), each
   retry at the previous `RunFinished`.
   If the tuning
   changed `xp_to_next`, older dungeons' ladder goldens may lose their outcome too: re-pick those the
   same way (issue #43: sfk_seed44, bfd_seed44 and rfk_seed44 became sfk_seed14, bfd_seed106 and
   rfk_seed141). Add both to
   `GOLDENS` and `OUTCOMES` in `crates/idle-sim/tests/golden.rs`. Then `just golden-update`. The app
   scripts' seeds (`crates/idle-app/scripts/{check,whole}.json`) must still clear the new dungeon:
   the Armory moved them 76 → 43 (I44.5), and 43 clears it only on its third try, so re-check them
   after any tune. 43 also clears the Cathedral on its second try after I45.7's tune.
4. `just career 36` (or as many hours as reach the cap at p90) writes
   `balance/career/<date>-career-<H>h.json`. Check `career_level_25`, `career_level_cap` and that
   the new dungeon is reached and cleared. If the pace check in `crates/idle-headless/tests/career.rs`
   moves, update it.
5. `just balance-check --strict`. The new rows must pass. (The RFC fresh-clear warn from issue #17
   was still open when SFK merged and is not this procedure's.)

### 10. Owner hand-off

Put these in the plan's hand-off section and the final summary comment:

- Watch a run of the new dungeon in the real client (the Windows build, `just dev-win`): the walk
  follows the rooms, fights stand on the floor, boss arenas face the boss. The owner comments by
  waypoint number for nudges.
- Frame the hall view (`just hall-view <slug>`) if the first guess is off.
- The loading screen in the picker.
- Names and numbers that are first passes (talents if the cap rose, boss tuning).
- The pace to the cap after playing it.

## Verification before the merge

`just check` at every task. From step 2 on, also `just sim-smoke`, `just validate` (0 warnings) and
`just export-check`. After steps 5 and 7: `just path-author-check`, `just asset-derive-check`,
`just asset-export-check` and `just check-wenilla`. At the end: `just smoke`,
`just balance-check --strict`, `just levels <cap> --strict`, and
`cargo run -p idle-headless -- run --seed 1 --dungeon dungeon:<slug>` finishing a run.

## Every file adding a dungeon touched

From Shadowfang Keep, Blackfathom Deeps, Razorfen Kraul, the Library, the Armory, the Cathedral,
Razorfen Downs, Uldaman, Zul'Farrak, Maraudon, the Temple of Atal'Hakkar, Blackrock Depths' two
parts, Blackrock Spire's two, Dire Maul's three wings, Scholomance and Stratholme's two (each `<slug>` and `<tag>` two or three
times), for a check against a plan or a branch
(`git diff --name-only main...HEAD`). Generated or tool-written files are marked (gen).

- Exporter: `tools/vmangos-export/dungeons.json`, `creature_kits.json`, `ability_spells.json`,
  `extra_items.txt`, `item_tags.json` (cap raise), `basic_attacks.json` (a new melee school,
  step 2), `export_report.txt` (gen),
  `content/base/generated/{creatures,items,loot,spawns}/<slug>.json` (gen),
  `content/base/generated/items/ragefire_chasm.json` (gen; new `extra_items.txt` rows such as a
  `bracket_blue` tier; an older dungeon's `generated/items/<slug>.json` when a tier change drops an
  item from `extra_items.txt` and its own loot places it back, I55.13), `tools/vmangos-export/tests/kits.rs` (pinned counts). The Library's
  `spawn_bounds` (I43.2) was a one-time exporter change: `tools/vmangos-export/src/{inputs,spawns,creatures}.rs`,
  `tests/creatures.rs`, `README.md`; the Armory (I44.2) let boxed rows share a map:
  `src/inputs.rs`, `README.md`; Blackrock Depths made `spawn_bounds` a list of 2D/3D boxes with the
  "held by no dungeon" report and gave a kit an optional `loot` (I53.2, I53.11: `src/{inputs,creatures}.rs`,
  `tests/creatures.rs`, `README.md`; `dump_facts.py --dungeon`).
- Content: `content/base/dungeons/<slug>/{dungeon,packs,path}.json` (`path.json` gen),
  `content/base/overrides/loot/<slug>.json` (a dump table replaced, step 1 "Wave adds' loot"),
  `content/base/abilities/creatures/<slug>.json`, `content/base/abilities/common.json` (a
  modifier's own ability), `content/base/auras/<slug>.json`,
  `content/base/gambits/<slug>.json`, `content/base/loot/<slug>.json`, `content/base/events.json`,
  `content/base/auras/run.json`, `content/base/modifiers.json`, `content/base/auras/modifiers.json`,
  `content/base/pack.json`, `content/base/README.md`, `crates/idle-content/tests/content_base.rs`
  (pinned counts and `<tag>_creatures_follow_spec_14`).
- Cap raise: `content/base/tuning/progression.json` (also for an `xp_to_next` change with no
  raise, step 9), `content/base/tuning/loot.json`,
  `content/base/tuning/gear_presets.json` (also for a `bracket_blue` tier with no cap raise),
  `content/base/items/random_gear.json`,
  `content/base/items/bracket_blue.json`, `content/base/classes/*.json`,
  `content/base/talents/*.json`, `content/base/auras/talents.json`; tests:
  `crates/idle-sim/src/progression/talent_tests.rs`, `crates/idle-sim/src/combat/tests/kits.rs`,
  `crates/idle-sim/tests/packs/gear/tuning/loot.json` (the gear test pack's bands).
- Walk and view: `tools/path-author/dungeons.json`, `tools/path-author/reports/<slug>.md` (gen),
  `tools/path-author/README.md` (only if a field gains a new use, as `bosses` did for BFD). Dire
  Maul's `open_sky_below_zero` was a one-time path-author change: `tools/path-author/src/{nav,lib,author}.rs`,
  `tests/fixture_wmo.rs`, `README.md` (I55.4).
- Assets: `tools/asset-manifest/files.txt`, `tools/asset-manifest/preload.txt` (gen).
- App: `crates/idle-app/scripts/{check,whole,varied,career}.json` (`career.json` only for a seed
  move), `crates/idle-app/tests/app/summary.rs` (its seed, when the XP curve moves),
  `crates/idle-app/tests/app/hall.rs`, `crates/idle-app/tests/app/whole.rs` (seed notes, or the
  wiped-last-dungeon allowance, step 8), `crates/idle-app/README.md`, `crates/idle-app/src/script.rs`
  (seed notes), `crates/idle-app/src/tables/fx.rs` (abilities with no visual),
  `crates/idle-app/src/scene/mod.rs` and `src/render.rs` (the failed-paths cap, step 8; once).
- Sim tests: `crates/idle-sim/src/run/tests/<tag>.rs`, `crates/idle-sim/src/run/tests.rs`,
  `crates/idle-sim/tests/golden.rs`, `crates/idle-sim/tests/golden/<tag>_seed*.json`, and
  `crates/idle-sim/tests/party_vitals.rs` when a new content shape trips it (Zul'Farrak's chained
  event fights, step 4). A sim fix a new dungeon exposes belongs in its task, with its own test
  and a spec change-log line: the temple's content moved `combat_view`'s property test onto a
  Cathedral run, where a mid-fight resurrect changed mana with no event, fixed in
  `crates/idle-sim/src/abilities/{effects,tests}.rs` (I52.6).
- Balance: `balance/targets.json`, `balance/reports/<date>-<slug>-*.json` (and the previous
  dungeon's, re-run when a new `bracket_blue` tier re-dresses its parties, step 9),
  `balance/career/<date>-career-<H>h.json`, `crates/idle-headless/tests/simulate.rs`,
  `crates/idle-headless/tests/career.rs`.
- Planning: `../planning/specs/14-dungeons.md` and, on a cap raise, specs 04, 05, 08, 12.
- The procedure itself: `docs/ADDING-A-DUNGEON.md` and `.claude/skills/add-dungeon/SKILL.md` (the
  last task's lessons; `.claude/skills/add-dungeon/dump_facts.py` when its parser trips), and any tool the procedure tripped on (BFD fixed `idle-headless levels`:
  `crates/idle-headless/{src/levels.rs,tests/levels.rs,README.md}`, I32.2).

Every golden under `crates/idle-sim/tests/golden/` and
`crates/idle-headless/tests/golden/rfc_seed1_fight1.explain.txt` move by content hash
(`just golden-update`).

Issue #31 also made the tools data-driven. That work is done once and is not a step for the next
dungeon:

- The exporter's dungeon set: `tools/vmangos-export/dungeons.json`, which replaced
  `dungeon_scales.json` and `enum Dungeon` (`tools/vmangos-export/src/`, `tests/`, `fixtures/`).
- `idle-headless levels`: `crates/idle-headless/src/levels.rs`, `src/main.rs`, `tests/levels.rs`.
  The validator's `[ABIL-040]` bound became the tuning cap (`crates/idle-content/src/validate.rs`,
  `crates/idle-content/tests/validate_coverage.rs`), and the career report gained `levels`
  (`crates/idle-headless/src/career.rs`, `tests/fixtures/career_report.json`).
- "Every dungeon" tests that read content: `crates/idle-sim/tests/party_vitals.rs`,
  `crates/idle-render/src/path_file.rs`, `crates/idle-app/src/{arenas,boot}.rs`,
  `crates/idle-app/src/hall/model.rs`, `crates/idle-app/src/scene/mod.rs`, and the rest named in
  issue #31's I31.3/I31.4.
- path-author's tables (`tools/path-author/src/{lib,lock,hall_view}.rs`), plus `entrance_trigger` and
  `aliases`, which the wenilla `record`/`probe` examples (`crates/idle-render-wenilla/examples/{record,probe}.rs`)
  read through `crates/idle-render-wenilla/examples/shared/dungeons.rs`.
