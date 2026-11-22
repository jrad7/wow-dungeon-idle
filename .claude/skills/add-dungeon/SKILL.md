---
name: add-dungeon
description: Gather the facts for adding a vanilla dungeon to wow-dungeon-idle (map spawns, creature levels and ranks, entrance and exit triggers, boss loot) from the pinned vmangos dump, then draft its spec-14 section and an issue-plan task list in issue #31's shape, for /triage-issue to post. Never changes code or content and never skips the owner's /approve. Use when an issue asks to "add dungeon X", or when asked to /add-dungeon <name> <map id>.
argument-hint: "<dungeon name> <map id> [issue-number]"
---

# Draft a new dungeon from the dump

The procedure a dungeon follows is `repo/docs/ADDING-A-DUNGEON.md`; the design rules
are spec 14 §3 (`planning/specs/14-dungeons.md`), and Shadowfang Keep (spec 14 §4,
`planning/issues/completed/issue-31.md`) is the worked example. Read all three first.

This skill **writes no code and no content**. Its output is two drafts: a spec-14 section
and an issue-plan task list. `/triage-issue` puts them into `planning/issues/issue-N.md`
and posts them, and the owner approves them with `/approve`. When an issue
plan is being triaged, this skill runs inside `/triage-issue` Step 2. Run on its own, it
writes the drafts to `planning/issues/drafts/<slug>.md` (not in git) and stops.

Paths: `REPO=~/wow-dungeon-idle/repo`, `PLAN=~/wow-dungeon-idle/planning`. The dump is
`$REPO/data/vmangos/mysql-dump/mangos.sql` in the **main checkout**, not in a worktree.
`$REPO/tools/vmangos-export/SOURCE.md` says how to rebuild it from the kept zip. The client
is at `/mnt/h/WOW-IDLE/Data`.

## Step 1: Facts from the dump

```bash
python3 -I ~/wow-dungeon-idle/repo/.claude/skills/add-dungeon/dump_facts.py \
  --dump ~/wow-dungeon-idle/repo/data/vmangos/mysql-dump/mangos.sql \
  --map <map id> --name "<a word of the dungeon's name>"
```

It reads only (about 6 s) and prints Markdown:

- **Spawned creatures**, highest level first: entry, name, levels, rank, spawn count,
  loot id. Vanilla dungeon bosses are mostly rank `elite`, not `boss`. Pick the bosses by
  name (the dungeon's named NPCs, one spawn each) and check them against a vanilla source
  you trust. Leave out rares (`rare elite`, the Deathsworn Captain case: spec 14 D4),
  critters, quest NPCs and event-only spawns, and list them in the section as left out.
  A `rare elite` with no `pool_creature` row stands there every run and is a boss, not a rare
  (Blackrock Depths' Roccor, Loregrain, Stilgiss and Verek, issue #53 D7); only a pooled chance
  spawn (Panzor) is left out as one.
- **`areatrigger_teleport`**: the row whose `target_map` is the map is the
  **entrance**. Its id is `entrance_trigger`, its target position is `entrance`, and
  its name goes in `entrance_source` as "vmangos areatrigger_teleport <id>, <name>". The
  "- Exit" row's target is the outside, near where the hall view's camera goes.
- **A shared map mixes dungeons.** `--map` prints every spawn on the map. Map 189 holds all four
  Scarlet Monastery wings, so its list mixes them, and the teleport table has one entrance per wing
  (issue #43). Read the `creature` rows' positions (a throwaway read of the same rows) and keep only
  the wing's: the spawns round its bosses and its entrance's target point. Plan a `spawn_bounds`
  box for the exporter row (the doc's step 1, "A map shared by several dungeons"), a box that holds
  no other wing's spawn; the box's ADT tile is the interior tile to read below.
  A second wing on the same map is fine: every row on the map needs a box and no two boxes may
  overlap or touch (issue #44; the Library's `[0, -533.33, 533.33, 0]`, the Armory's
  `[1600, -533.33, 2133.33, 0]`). No exporter task is needed for it any more. A box may span
  tiles: the Cathedral's spawns straddle two, so its box is `[533.33, 1066.67, 1400, 1600]`
  (issue #45), and x ≥ 1400 is left for the Graveyard. Once a row exists, `--dungeon <slug>`
  prints only the spawns its boxes hold (the exporter's rule), so census each wing with it.
  Wings may share one interior WMO, not only a map (Dire Maul, map 429, issue #55: every wing's
  `interior.wmo` is `kl_diremaul_instance.wmo`). The boxes then keep the spawns apart but not the
  scene, so plan each walk's check that every waypoint stays in its wing's box, give each wing its
  own hall-view camera at its own exit (`models_freed.rs` covers every wing's run with no new test). Plan all the
  wings' exporter rows and boxes in the first export task and census them at triage with
  `--dungeon` (Dire Maul: 279 + 318 + 265 = 862, none unheld). An issue that adds several wings
  (Dire Maul's three, 60 kits) plans them in ladder order, each wing's export tasks (about nine
  kits each; seven in all) then its dungeon task, then one app task and one balance task for all.
  A courtyard open to the sky below z 0 needs path-author's `open_sky_below_zero` on the entry.
- **One dungeon or several.** A very large map with one entrance (Blackrock Depths, map 230, 1095
  spawns, levels 48–59) may be split into several dungeons (issue #53, spec 14 §3.2 `[DGN-072]`;
  the doc's step 1, "A map split into several dungeons"). Offer it as an owner decision, with the
  line at the map's own gates (BRD: the Shadowforge Lock). Each part's `spawn_bounds` is a list
  of boxes, 3D (`[x0, y0, z0, x1, y1, z1]`) where floors stack; census each part with `--dungeon`
  and check the parts and the report's "On a shared map, held by no dungeon" list add up to
  `--map`'s total, with that list empty. The parts may share the portal (two path-author entries
  with one trigger). Plan one exporter-row task for both parts' rows, then each part as a whole
  dungeon. Draw the line at a gate (BRD's first line, at the Grim Guzzler, moved to the Lock in
  rev 3), and census the drafted boxes at triage: BRD's were never moved after. A creature in both
  parts gets one kit, on the side most of it stands. Expect the career to farm the harder part
  with under-levelled heroes (the career player takes the highest open tier), so plan the career
  rows between the parts' levels as possible recorded misses (issue #53: `career_level_40`–`_50`).
  BRD's two parts were 62 kits in six export tasks, three per part.
  Where the parts share the portal and part right after it (Blackrock Spire, map 229, issue #54),
  the line can be height alone: UBRS is everything above the Dragonspine Door (z 71), two 3D boxes
  a part. Quote the census margins (the highest spawn of the lower part, the lowest of the upper)
  so the boxes are proven, not guessed. Offer vanilla's display names for the parts where vanilla
  has them ("Lower Blackrock Spire", issue #54 D1). The Spire's 64 kits took seven export tasks.
  Offer leaving out trash with few spawns (fewer than five) as an owner decision (issue #54 D10).
  Where each part has its own portal on one open-sky map (Stratholme, map 329, issue #57: Main
  Gate 2216/2217, Service Entrance 2214), draw the line at the city's gates from their
  `gameobject` rows (Elders' Square's two portcullises, the Gauntlet Gates); 2D boxes are enough
  under open sky. Where a part has two entrance rows at one gate, plan the walk task to take the
  shorter walk. Street creatures standing on both sides are kitted once, in the part most of them
  stand in, and the other part's packs reuse them. Stratholme's 44 kits took six export tasks.
- **Creatures another dungeon already kits.** A later wing often spawns earlier wings' trash (the
  Cathedral: the Armory's Myrmidon and Defender, the Library's Monk and Chaplain). The exporter
  allows one kit per entry, so plan those packs to use the existing creatures as they are (spec 14
  §3.2 "Reused creatures"), count only the new creatures as new kits, and say in the plan that the
  new scales do not move the reused ones: tuning leans on the new trash and boss auras.
- **Bosses with no spawn row.** A summoned boss (Razorfen Downs' Tuten'kash, at the gong) or one
  the pinned dump lacks (Plaguemaw the Rotting, patch 10) is not in `--map`'s spawn list. Take the
  dungeon's bosses from a vanilla source, find each one's entry by name in `creature_template`, and
  plan a kit (the exporter accepts no spawn row) and a walk stand-in: the summoning `gameobject`'s
  point, else a floor point in the boss's room proven by another spawn (issue #46). Summoned adds
  (Amnennar's Frost Spectres) are kits with no spawn row too. Check left-out candidates against
  `pool_creature` (rares), `patch_min` (later-patch content) and `game_event_creature`: a spawn
  row held by an event row is an event spawn, left out (Scholomance's Lord Blackwood, the Scourge
  Invasion; his row stays unkitted in the spawns file). A boss summoned in the air (Kirtonos the
  Herald: AzerothCore's `KirtonosSpawn` snaps to no floor) gets his stand-in on what summons him
  (the Brazier of the Herald); one vmangos neither spawns nor scripts (Darkmaster Gandling) takes
  AzerothCore's `creature` row for him (issue #56).
- **Many kits.** Over about 15 kits, plan the trash and the bosses as two export tasks (issue #46:
  16 trash, 6 boss and add kits), with the boss packs' opening auras in the dungeon task.
  Uldaman's 18 trash and 11 boss and statue kits split the same way (issue #47).
  Maraudon's 32 kits split in three (issue #49): outer wings' trash, inner falls' trash, then
  bosses and wave adds. Split trash by area. The Temple of Atal'Hakkar's 36 split in four of
  nine kits each (issue #52: ring trash, inner trash, the first nine bosses, the last six with the
  event's adds); about nine kits is one session's export task. A boss whose melee school has no entry in
  `tools/vmangos-export/basic_attacks.json` (Noxxion: nature) needs a new shared basic attack there.
- **A map of its own.** A map holding one dungeon (Uldaman's map 70) needs no `spawn_bounds`,
  however many spawns it has.
- **Vanilla wings in one run.** A map whose wings vanilla splits by entrance (Maraudon's purple,
  orange and inner wings, two `areatrigger_teleport` entrances and two exits) can be one dungeon
  when the issue asks for one run (issue #49). List every entrance and exit, and put the choice of
  entrance in an owner decision: the one whose walk crosses every wing end to end, with the bosses
  ordered along it. The other entrance is left out, never a second start; the hall view uses the
  chosen entrance's exit.
- **Loot and scripts.** A boss whose loot is all random-property items has no gear of his own (the
  exporter skips them; Uldaman's Revelosh): say so instead of listing his drops. He still gives
  one item from the dungeon's `boss_loot_floor` (`[PROG-062]`), which the dungeon task must name
  (the chest's one-pick pool). Count the export's Uncommons before naming `chest_greens`: a
  dungeon that exports none (Scholomance: 73 Rares, 2 Epics) uses `boss_drops`, every exported
  Rare (issue #56). Seasonal rows (`CONDITION_ACTIVE_GAME_EVENT`) are dropped by the exporter:
  check the report's `Loot event row skipped` list for the new dungeon, and treat any novelty that
  still exports (required level 0, item level 1) as a bug (issue #58). Check each wave add's table too: it must not reach its boss's
  one-pick items (`wave_adds_never_carry_their_boss_picks`; vmangos gives Noxxion's Spawn his
  Rares at 80 %); plan a whole table in `overrides/loot/<slug>.json` for such a row (issue #51).
  A boss whose reward is a chest (Doom'rel's Chest of the Seven) has no creature table: the
  chest's loot is in `gameobject_loot_template` (by the chest `gameobject_template`'s `data1`),
  which this script does not read, so read it with a throwaway query and plan an authored
  table named by the kit's `loot` (issue #53, I53.11), not an override.
  The dump holds
  EventAI scripts (`creature_ai_events`, `creature_ai_scripts`) for the creatures that use them
  (Zul'Farrak's Theka, Antu'sul, Zum'rah: health marks and summons); read those first. For bosses
  scripted in C++, confirm spell ids and health marks against a public `smart_scripts` table such as
  AzerothCore's, and mark them as from there. Follow a summon spell in `spell_template` to the
  creature it summons (Antu'sul's Minion is the Servant of Antu'sul, not the Broodling standing
  near him; issue #48), and read a debuff's effect before calling it damage (Scarab Plague is a
  stat drain). `dump_facts.py`'s row parser takes `spell_template`'s exponent numbers. Read
  each boss's `creature_template` auras too (Rivendare's Unholy Aura, a party shadow pulse, is
  only there), and search vmangos' C++ for adds as well as bosses (the Crimson Guardsman is in
  `boss_timmy_the_cruel.cpp`; summon points are in `instance_<name>.cpp`; issue #57). A trash
  table that shares a world reference with a boss's can reach his picks (Stratholme's Black Guard
  Sentry and Ramstein): plan a `content/base/overrides/loot/<slug>.json` for it. A throwaway
  read of the `creature` rows' positions must count `id2`..`id5` as `dump_facts.py` does, or
  creatures that share a row go missing (issue #52's triage tripped on that).
- **Scripted gates.** Where bosses open one another's way, the order is in the instance scripts:
  read vmangos' and AzerothCore's `instance_<name>.cpp`, cmangos' `<name>{.h,.cpp}` and the EventAI
  "Set Instance Data" rows, and agree them. The Temple of Atal'Hakkar: the six balcony defenders
  drop the forcefield round Jammal'an and Ogom; Jammal'an's death brings Dreamscythe and Weaver
  down and frees Eranikus; Atal'alarion and the Avatar gate nothing (issue #52). The gates set the
  boss order. A boss hidden until a gate opens is fought where he walks in, not at his spawn row:
  plan a `bosses` stand-in there. path-author's `--orders` keeps only the last boss last and
  knows no other gate, so plan the walk task to score the gated candidates as the plan's own
  order and quote the rank (Scholomance: Jandice before Kirtonos, rank 1339; every shorter order
  put Kirtonos first). Current wiki pages describe later patches (the temple's: 4.0.3,
  no basement), so trust the scripts and the dump over them.

Then run it again with `--loot <boss entry>,<boss entry>,...` for the bosses' drops (reference tables
followed). Notable loot in the section comes from this output only, never from memory.

The map's directory, interior WMO and loading screen are in the client, not the dump.
Read them from the client, not from the folder names (the doc's step 1, "Reading the
interior"):

- **Reading the client.** `just asset-manifest` lists only the manifest (`files.txt`), so a new
  dungeon's files are mostly not in it, and `data/client` holds only those. Read the client
  itself with wenilla's `mpqx` (a debug build:
  `~/wow-dungeon-idle/wenilla/target/debug/mpqx /mnt/h/WOW-IDLE/Data <virtual path> <out>`; it
  names the archive it read from and exits 2 on a delete-marked path). The map's folder is its
  `Map.dbc` directory name (RFK's map 47 is `RazorfenKraulInstance`). It can be spelled unlike
  the dungeon: Maraudon's is `Mauradon`, while its WMO folder is `kl_maraudon/` and its loading
  screen `LoadScreenMaraudon.blp`. Read each path from the client, and name the slug and aliases
  after the dungeon, never the folder's spelling.
- **Interior WMO.** Read `world/maps/<folder>/<folder>.wdt` (chunks: 4-byte reversed tag,
  little-endian `u32` size). For a one-WMO map (no ADT tiles), the interior is the WMO
  named in the WDT's `MWMO` chunk. BFD's map folder is `blackfathom/`; its WMO folder `world/wmo/dungeon/kl_blackfathom/` holds two root WMOs; the WDT
  names `blackfathom_instance.wmo`, and the other, `blackfathom.wmo`, is the outside the hall
  view uses. For a tiled map the WDT's `MWMO` is empty: read the tiles' ADTs
  (`<folder>_<a>_<b>.adt`) and take the WMO their `MWMO` chunks name. RFK's six tiles: four place
  `kl_razorfen/razorfenkraul_instance.wmo`, the interior. Uldaman (map 70) is one WMO like BFD:
  the WDT names `kz_uldaman_b.wmo`; `kz_uldaman_a.wmo` is the outside, on map 0. Read every tile: Razorfen Downs has 24
  and only `_29_27` and `_30_27` place one (`kl_razorfen/razorfendowns_instance.wmo`).
- **Outdoor map.** A tiled map whose tiles place no dungeon WMO at all (Zul'Farrak's 21 desert
  tiles: troll huts, ruins, a gate) is the first outdoor case (issue #48). `interior.wmo` is then
  the map's main building where the walk starts (spec 13 §6): Zul'Farrak's city gate
  `tanarisruins/tanarisruins15.wmo`, placed 30 yards from the entrance. If the exit's continent
  tile places the same building, the hall view uses it too. Plan the walk on terrain with no
  `links` (Zul'Farrak needed none) and expect a long walk and a large export (+709 files).
- **Exterior (hall view).** From the "- Exit" row's target point (x, y) on the continent, the ADT
  is `<continent>_<floor(32 - y/533.333)>_<floor(32 - x/533.333)>.adt`; its `MWMO` (and a
  neighbour's) names the outside WMO. RFK: exit (-4463.3, -1664.3) -> `kalimdor_35_40.adt` ->
  `kl_razorfen/razorfenkraul.wmo`.
- **Loading screen.** Read `Interface/Glues/LoadingScreens/LoadScreen<Name>.blp` with `mpqx` to
  confirm the real name, taking `<Name>` from `LoadingScreens.dbc`'s row for the instance,
  not from the map's name (Stratholme's row `InstanceStratholme` names the misspelt
  `LoadScreenStrathome.blp`; `LoadScreenStratholme.blp` does not exist, issue #57) (SFK's guess `LoadScreenShadowfang.blp` was wrong; the file is
  `LoadScreenShadowfangKeep.blp`; BFD's `LoadScreenBlackfathomDeeps.blp` was right; RFK's is
  `LoadScreenRazorfenKraul.blp`, and `LoadScreenRazorfen.blp` does not exist). Mark it **unconfirmed** only if the client
  could not be read; `just asset-derive` checks it again in the plan's assets task.
- **Water and several spawn points.** Note a boss that spawns under water (BFD's Old Serra'kis:
  the walk needs a `bosses` stand-in on dry floor) and a boss with several spawn rows (BFD's
  Lorgus Jett: three; path-author takes the nearest), so the plan's walk task names them.
  A cavern dungeon with big drops and lakes may need many: Maraudon's walk took six `links` (seams
  between wings, a swim, the waterfall drop and two more drops) and four stand-ins (a boss on a
  one-node island, one on a ledge, one under the lake, one on an unreachable island; issue #49).
  Plan the walk task to find them with a probe, and to write each stand-in into the section.
- **Totems.** Vanilla casters that drop totems (RFK's Totemics, Sages, Seers) have no totem
  units here (`Summon` stays unused): plan each totem as its effect on the caster's ability (a heal
  over time, a party aura, a direct hit) and say so in the section.

## Step 2: Fit it to the game

- **Levels.** `level_range` runs from the trash floor to the final boss (spec 14 §3.2),
  not vanilla's LFG band. Read the current cap:
  `grep level_cap $REPO/content/base/tuning/progression.json`. If the range's top is above it,
  the plan raises the cap first (doc step 0). Run `just levels <top> --strict` in the repo
  and quote its report: at or below the cap, exit 0 means no raise (BFD: `levels 28` at cap 30).
  A raise goes to the next talent tier at or above the top (RFK's 33 raised the cap to 35), and
  its tasks come right after the spec task (issue #40: I40.2, I40.3; issue #43: I43.3, I43.4).
  Do not promise the pace moves only the new levels' XP: the career farms the new dungeon from
  about level 19, so its tuning can move earlier levels too (issue #43 moved 16–24).
- **Ladder.** `tier` is one more than the current top tier, and `unlock_requires` is the
  dungeon at that tier (`grep -h '"tier"\|"id"' $REPO/content/base/dungeons/*/dungeon.json`).
- **Bosses.** Bosses go in vanilla walk order, with the final boss at `clear_at_node`. Give each
  two mechanics, written in spec 05 terms (abilities, auras, triggers, `Inactive`/`Activate`
  adds). Name a vanilla mechanic that has no primitive and simplify it. Never plan a new
  primitive; that needs an ADR, and an owner decision says so.
  A boss that enters when another dies (Whitemane after Mograine) is `inactive_at_start` and
  is woken by a watch aura the first boss puts on the party (`OnEnemyDied` → `Activate` on
  `all_enemies`), not by a trigger on the inactive unit or an `on_hp_below_bp` line, which both
  fail (the doc's step 3). Plan "once at N % health" abilities as `self_hp_below_bp` gambit rules
  with fight-long cooldowns, not a gambit-swap aura. An add wave at a health mark (Amnennar's
  spectres) is adds `inactive_at_start` and `optional` in the boss's pack, woken by the boss's
  opening aura (`on_hp_below_bp` → `Activate` on `all_allies`): one wave, as `Activate` wakes every
  waiting add. A vanilla silence is a hit plus an `interrupt` (no silence flag). Several bosses
  fought together (Uldaman's Lost Dwarves) are one pack of `Boss` units, all active, won when all
  die; each still needs two mechanics, so plan a shared ability (`heavy_strike`) for any with one.
  Waves of trash between two boss nodes (a vanilla stair event) are a fixed event node whose
  default option fights them in turn, and boss groups fought back to back are one boss node of two
  packs with no restore (spec 06 §5.1; Zul'Farrak's pyramid, issue #48). Plan a walk `ends` point
  for the event node and say that its rolled trash adds fights the pacing band does not count.
  A vanilla event that summons its boss (the temple's Eternal Flames, then the Avatar of Hakkar,
  no spawn row) is a fixed event node fighting the waves, then the boss's own node, with a
  `bosses` stand-in at the summon point. A gate of several bosses fought one at a time (the six
  defenders) is either a boss node of up to three packs with no restore or one node per boss; put
  it to the owner as a decision with the run length each gives (issue #52 D3: the owner chose one
  node each, twelve boss nodes in all).
  A vanilla event that sends one of several bosses at random (BRD's Ring of Law, six champions)
  is a fixed event node with one equal-weight outcome per boss in each option (issue #53 D8).
  Paired bosses fought in turn (the Seven) are a boss node of up to three packs of two `Boss`
  units; a fourth fight is the next node. A healer in a boss's pack (Moira) is `optional`, but
  `optional` frees only a unit that never woke, so plan her to flee when left alone
  (`ability:common.flee`). Check that each zone's pack weights in the section sum to 100.
  A vanilla immunity that would make some comps unable to win becomes a damage reduction (Theka).
  A boss freed when several adds die (Emberseer after his Incarcerators) cannot follow a
  sequence's trash pack (the validator wants a `Boss` in every boss pack): plan one pack, the boss
  `inactive_at_start`, a party watch aura stacking a counter on each enemy death, and
  `on_stack_max` → `Activate`; drop the adds' flee, as a fled unit fires no death trigger
  (issue #54 I54.10). An event that brings its boss may come twice in a part (the Rookery and
  Solakar, the Stadium and Gyth): each is an event node, then the boss's node with a stand-in.
  "Gyth drops Rend at 20 %" is a two-pack sequence, Rend on foot. Adds vanilla spawns on a
  boss's death (Smolderweb's Spiderlings) become a wave at 50 %.
  For the C++-scripted bosses, read AzerothCore's `boss_*.cpp` at triage when you can: in issue
  #54 the export tasks found the plan's guesses wrong for several (Omokk, Wyrmthalak's summons,
  the Rookery's and Stadium's ranks), and marked each fix in the spec section.
  A once-a-fight buff needs its own fight-long ability when the shared one is shorter than its
  cooldown (Grimlok's Bloodlust): a `self_hp_below_bp` rule recasts it otherwise.
- **Talent tier on a raise.** Source the new tier from each spec's unused talents, then the
  neighbouring tree's capstones (tier 45, issue #45); check the icons in the client. By tier 50
  (issue #47) some specs have neither left: plan a stronger rank of a lower tier's effect, noted
  per talent, as an option in the cap decision. Tier 55 (issue #49) still found all 32 without
  that fallback, from passed-over utility and defensive talents recast as damage taken, health or
  threat, and the class's other trees; plan spec suffixes for same-name auras (ten at 55). A gear
  band at 50 has few real items (five; twelve stand-ins), and at 55 seven real and ten stand-ins:
  plan stand-ins for the missing slots. 60 is the last cap (issue #53; its `[60, 64]` band is all
  stand-ins), so no later dungeon plans a raise. A dungeon whose creatures pass 60 (Upper
  Blackrock Spire, 58–62) gets a band that stops at 60 and keeps its creatures' dump levels; the
  exporter takes up to 63 (issue #54 D2). Its `bracket_blue` tier at 59 is thin (two worn Rares). Dire Maul's three
  wings past the cap (issue #55) moved no career row: the career clears them right after UBRS
  (about 136–140 h) and the cap stays in band. Leave `xp_to_next` alone unless a row misses, and
  plan the run-duration bands as measured in the balance task (Dire Maul's first guess was long).
  A new `bracket_blue` tier that outwears higher items re-dresses older dungeons' geared parties:
  plan their geared reports re-run. A raise turns the old cap's career band into
  a fixed `career_level_<old cap>` row.
- **Trash.** Group the spawns into 3–4 zones and packs of 2–5 (spec 13 §3.2), weighted by
  spawn count.
- **Balance is a rough tune.** The owner does not want a dungeon plan blocked on balance or a
  golden seed ("just get it working", issue #43). Plan the first goldens with a rough tune of the
  scales inside the dungeon task, and never plan a test of a party that obviously cannot win.
  Plan goldens past the Library on random parties (no ladder seed clears it with the level-18
  hero; issue #44). A one-boss dungeon may miss `wipe_spread`, and the career can rule out a
  tune that makes the healer count (the Armory's `healer_matters` miss): plan both as misses the
  balance task may record, not blockers. Plan boss tuning as hidden opening auras with
  `damage_done` and health modifiers (attack power barely moves creature melee; issue #45), and
  plan retry goldens to start each retry at the previous run's `RunFinished` tick. A dungeon with a
  long walk slows the career at its levels (Razorfen Downs, issue #46): plan that `xp_to_next` over
  those levels may ease (Uldaman's longer walk needed none: check with `just career` first), and
  that the app scripts may need more runs of a hard dungeon rather than a new seed (Uldaman: five).
  The career reaches a new dungeon right after the previous one's first clear, at the previous
  dungeon's levels; if it wipes there often, the next career band slips (Zul'Farrak: level 35, fixed
  by `xp_to_next` 30–34 −18 %). Plan that as a possible spec-12 change in the balance task.
  A walk far longer than the last one's moves the whole stretch it is farmed at: Maraudon's 6166
  ticks paid half Zul'Farrak's XP per tick, and `xp_to_next` 26–54 came down (×0.58–0.70, issue
  #49). Plan the balance task to run `just career` before the dungeon tune, and to expect a trash
  count above 8–10 on a walk that long (Maraudon 11.4, a recorded miss).
  The reverse happens too: a dungeon whose top-level elites pay far more XP per tick than the
  last one's walk makes the career too fast (the temple put the cap at 85 h, band 110–150), and
  `xp_to_next` goes up over the levels it is farmed at (issue #52: 40–54 ×1.6–1.79). Plan the
  balance task to tune it either way, and to re-run the previous dungeon's geared reports when a
  new `bracket_blue` tier reaches its levels.
  Plan the balance task to read the trash-fight band as well as the clear rate: a wide band's
  first scales (Uldaman 35–47) hit the clear rate with trash fights under the floor. A wipe golden
  that is a prefix of a retry golden ends after the wipe's `RunFinished`, as a `ticks` budget that
  ends mid-run records "cleared".
- **Modifier and prelude.** Propose one run modifier (D5's pattern) and one prelude event
  of the dungeon's own, as owner decisions with a recommendation each.

## Step 3: The drafts

1. **Spec-14 section**, in §4's shape: interior, levels and unlock, segments and zones,
   trash packs, bosses, notable loot, run modifier, prelude event, tuning targets. Use new
   `[DGN-NNN]` tags after the last one in spec 14 (`grep -o 'DGN-[0-9]*' $PLAN/specs/14-dungeons.md | sort -u | tail -1`).
2. **Owner decisions**, as issue #31's D1–D9 where they apply: the cap (if it must rise),
   the ladder place, which bosses, the modifier, the walk (generated now, recorded later),
   and the progression pace if the cap rises.
3. **Task list** in issue #31's order. Each task block has Why / Spec / Files / Steps /
   Tests / Done / Prereqs, and the files and commands come from the doc's step:
   - (cap raise only) base stats + cap + gear band (I31.6), talent tier (I31.7);
   - spec 14 section and spec edits (I31.1);
   - creatures, kits, abilities, auras, gambits, exported (I31.8; doc steps 2–3);
   - dungeon, packs, chest, prelude, modifier, walk, hall view, first goldens (I31.9; doc
     steps 4–6);
   - assets and the app's per-dungeon places (I31.10; doc steps 7–8);
   - balance, goldens, career (I31.11; doc step 9);
   - the last task updates `docs/ADDING-A-DUNGEON.md` with anything the dungeon taught,
     and ends its commit with `Closes #N`.

   Leave out issue #31's tooling tasks (I31.2–I31.5, I31.12's doc and skill). That work is done.
4. **Hand-off** from the doc's step 10.

## Rules

- Never change files under `$REPO` (code, content, tools, docs). The drafts go in the plan or
  in `planning/issues/drafts/`.
- Never post to GitHub yourself, outside `/triage-issue`'s own steps. Never push.
- Never treat a plan as approved. Only `just issues approval N` decides that
  (`docs/ISSUE-WORKFLOW.md`).
- Facts from the dump or client are quoted with where they came from. Anything you guessed
  (a WMO path, a loading screen, a hall-view camera) is marked as a guess.
