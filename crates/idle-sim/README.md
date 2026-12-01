# idle-sim

The deterministic simulation: `Game`, `GameState`, tick loop, commands,
events, RNG streams, snapshots, and every gameplay system (combat, abilities,
run, guild, progression, loot, policy, offline, save).

- **Specs:** 01 §4.2 and §6 (`[ARCH-020]`–`[ARCH-022]`, `[ARCH-060]`–`[ARCH-064]`),
  03 (module map §11), and the system specs 04–08, 11.
- **Depends on:** `idle-content`.
- **Must not depend on:** Bevy, wenilla/benilla, `idle-render`, `std::time`,
  thread RNGs, threads, the filesystem, floats, `HashMap`/`HashSet`, unsafe.
  Must build for `wasm32-unknown-unknown` (`just wasm-sim`).

- **Fences:** `clippy.toml` (banned types/methods), `[lints]` in `Cargo.toml`
  (`unsafe_code` forbid, `clippy::all` + `float_arithmetic` deny),
  `tests/dependency_rules.rs` (workspace edges vs spec 01 §4; no Bevy/wenilla
  reachable; no `getrandom`/`fastrand` entropy reachable from idle-sim or
  idle-content), `tests/float_fence.rs` (no float literal in idle-sim or
  idle-content source, which catches untyped floats clippy cannot see).
  `just lint-fence` proves the bans fire.

## Surface (tasks 1.2.1–1.9.3)

- `Game` (`lib.rs`): `new(content, seed)`, `apply(Command)`, `tick()`,
  `drain_events()`, `pending_choice()`, `auto_answers_choice()` (the next
  tick answers the pending choice by policy), `snapshot()`, `now()`, `phase()`,
  `state()`, `state_hash()`, `autosave_due()` / `mark_saved()`,
  `set_explain(on)` / `drain_explain()` (the `--explain` gambit trace,
  `[COMBAT-092]`: rendered selections with their tick, kept on `Game`
  outside `GameState`, so no hash sees it). `tick()` runs the
  `SYSTEMS` table in spec 03 §3 order (clock, policy, run, hub, autosave;
  `[SIM-010]`) and is a no-op while a choice waits for the player
  (`[SIM-002]`). The systems are stubs until their tasks land.
  `check_invariants()` (tests and feature `sim-debug`) lists the spec 12
  §3.2 invariants the state breaks (`invariants::Violation`): INV-HP,
  INV-ATB, INV-RES, INV-THREAT, INV-TERMINATE (`tuning:run`
  `max_run_ticks`), INV-PARTY5, INV-IDS, INV-AURA, INV-CHOICE.
  A fight that reaches `tuning:combat` `combat_max_ticks` ends as a wipe
  with its party standing (`[COMBAT-082]`, ADR-0040, `combat::death::check`).
  `step_start()` before a step and `check_step(&start, &events)` after it
  cover the rows that need the step (INV-IDS across it, INV-EVENT-REF).
  `just test` enables `sim-debug`, and the property test checks both after
  every command and tick (`[TEST-010]`).
- `state` — `GameState` (crate-private fields; ids, guild, run, pending
  choice, settings), `Tick` (`TICK_MS`, `TICKS_PER_SEC`), instance ids
  (`HeroId`, `ItemInstanceId`, `RunId`, `ChoiceId`, `UnitId`) and
  `IdCounters` (`[DOM-003]`), `Phase` (the 9 phases the command matrix and
  the snapshot use), `RunPhase`, `RunOutcome`, `Choice` (with
  `context: Option<ChoiceContext>`, `TalentPick { hero, tier }` for a
  run-end talent pick, task 1.7.5, `LootRoll { item_instance, item }` for a
  boss drop, issue #7), `Settings`,
  `Policy`, `Speed`, `Appearance`. All serde; content ids are strings
  (`[DOM-031]`).
- `save` (task 1.8.1) — spec 11 §3.1, §3.5, §3.6. `SaveFile` (envelope +
  `GameState`, `SaveSummary`), `encode(game, created_unix, last_seen_unix,
  Style::{Pretty, Compact})` (the fight in progress at `game.run.combat`
  as id strings, `save::combat::SavedCombat`), `decode(content, bytes) ->
  LoadOutcome { game, warnings, migrated_from, created_unix,
  last_seen_unix, summary }` or `LoadError` (`BadJson`, `FromTheFuture`,
  `Migration { step }`, `CoreContentMissing`). `CURRENT_FORMAT_VERSION`,
  `MIGRATIONS` (on `serde_json::Value`, `[SAVE-040]`), `migrate`.
  Format 3 (task 1.2.6) adds `SaveFile.event_seq`
  (`Game::next_event_seq`), so a loaded game numbers its events on from
  the saved one. Format 4 (task 1.4.5) adds `PartyMember.carried`
  (migration 3 → 4 is a no-op: absent means empty). Format 5 (task
  1.5.7) adds `GameState.progress` (migration `v4_progress` rebuilds its
  clears from `Guild.history` and a cleared run in progress; `decode`
  fills `unlocked_modifiers` from the cleared dungeons'
  `unlocks_modifiers`, `reconcile::unlocks`, on every load, so a
  content update's new unlock reaches a save too, ADR-0031). Format 6 (task 1.7.5) adds
  `Choice.context` (migration `v5_choice_context` gives a pending
  `TalentPick` its hero and tier from `Run.offer`). Format 7 (task 1.5.5)
  adds `Run.pending_kills` (migration 6 → 7 is a no-op: absent means
  empty). Format 8 (task 1.4.10, ADR-0029) adds `CarriedInstance.at` and
  the fight's `ended` and per-unit `spent` (migration 7 → 8 is a no-op:
  a carried state with no `at` mirrors unshifted). Format 9 (task 1.4.11,
  ADR-0034) adds per-unit `down_since` in the fight (migration 8 → 9 is a
  no-op: a unit saved down by format 8 has no tick to freeze at). Format 10
  (task 5.3.3, ADR-0048 D7) adds `Settings.repeat_runs: Option<bool>`, left out
  when `None` (migration 9 → 10 is a no-op: absent follows auto-pick;
  fixture `tests/saves/v10.json` sets it). Format 11 (issue #7) adds
  `Run.loot_rolls`, `ChoiceContext::LootRoll` and the per-run `loot_roll` RNG
  stream (migration `v10_loot_roll_stream` seeds it as `begin_run` would;
  fixture `tests/saves/v11.json`); a held item content lost goes to the bag
  quarantined and its `LootRoll` is asked again (`reconcile::pending_roll`);
  a pending Roll/Pass `LootRoll` from before issue #12 is asked again as
  Need/Greed/Pass for the same item (`LoadWarning::LootRollRenewed`).
  Format 12 (issue #17) adds the preparation fight (no-op migration). Format
  13 (issue #33) adds `Hero.inventory` (absent = empty) and migration
  `v12_personal_inventory` turns `settings.auto_equip` off; an old save's bank
  items stay in `Guild.bank` (fixture `tests/saves/v13.json`).
  Format 14 (issue #61) adds guild missions: `Guild.missions` (left out when
  empty), `Guild.mission_board`, `IdCounters.next_mission` and the `mission`
  RNG stream (migration `v13_missions` seeds it from `master_seed`, as
  `Rng::new` does; fixture `tests/saves/v14.json` holds a mission, a
  board and a mission recruit in the queue). Under the same format, I61.4
  adds `Origin::Mission { mission, tick }`, `Candidate.source_run:
  Option<RunId>` (a `Some` serializes as the bare id, as before) and
  `Candidate.mission` (left out when `None`). On load a board offer content lacks is dropped, and a mission whose
  def is gone or whose heroes all left the roster is dropped with no reward
  (`LoadWarning::MissionDropped`).
  Format 15 (issue #68) adds `Hero.abilities: Vec<LearnedAbility { ability,
  quality }>` (left out when empty) and the `ability` RNG stream (migration
  `v14_abilities` seeds it from `master_seed`). The migration rolls nothing:
  load's reconcile drops an ability content lacks or the spec's pool no
  longer lists (`LoadWarning::AbilityDropped`), then refills every hero to
  its level's count on the `ability` stream (roster by id, queued
  candidates, run party by slot), so a format-14 save's heroes get theirs
  (`[SAVE-071]`; fixture `tests/saves/v15.json`).
  Format 16 (issue #71) adds `ItemInstance.merged`, the copies merged into an
  item (left out at 0; no-op migration `v15_item_ranks`; fixture
  `tests/saves/v16.json`).
  Reconciliation (`save::reconcile`): unknown items are kept with
  `ItemInstance.quarantined` (off a roster hero into its own inventory), unknown
  talents dropped with their tier pending again, an unfinished run naming
  missing content abandoned and its loot handed to the heroes (`[SAVE-050]`, `[SAVE-051]`), a
  settled run's invite unable to take a random whose race/class/spec is
  gone (`RecruitUnavailable`), a pending `EventDecision` whose option labels
  content changed asked again (`EventOptionsRenewed`, task 1.8.5), a saved vendor stock
  that breaks the content stock rule trimmed (`VendorStockTrimmed`, task 1.8.11), a hero's own gambit list
  (`gambit_overrides`, `[COMBAT-075]`) held to the content gambit rules
  (`idle_content::player_gambit_problems`): a breaking rule dropped
  (`GambitRuleDropped`), an empty list back to the spec default
  (`GambitsReset`), and `Settings.policy` held to the `SetPolicy` rules
  (task 1.2.8: a repeated kind's later entry dropped,
  `PolicyKindRepeated`; a rule `check_rules` rejects dropped,
  `PolicyRuleDropped`; a kind left with no rule back to its content
  default, `PolicyReset`); `LoadWarning`s for each. A fight in progress rebuilds
  a hero unit's rules from its reconciled list when load dropped one. A loaded game is not autosave-due until
  `autosave_interval_ticks` after the loaded tick. Fixtures:
  `tests/saves/v<N>.json`, loaded by `tests/saves.rs` (`[SAVE-041]`); the
  ignored `save::tests::print_fixture` prints the current one.
  Export/import (task 1.8.3, spec 11 §3.2, §3.4, `save::export`):
  `export(game, created_unix, last_seen_unix)` and `export_bytes(slot
  bytes)` give one `WDI1:` + base64(gzip(compact JSON)) line
  (`[SAVE-030]`; a slot's JSON only loses its whitespace, non-JSON bytes
  export as they are, `[SAVE-070]`);
  `import(content, text) -> Imported { bytes, outcome }` or `ImportError`
  (`BadMagic`, `Base64`, `Gzip`, `TooLarge { limit }` at
  `tuning:save.export_max_bytes`, `Load`; bytes after the one gzip
  stream are `Gzip`), with `Imported::preview()`
  (the loaded game's `SaveSummary::of`, last seen, `migrated_from`,
  warnings) before any slot is
  written (`[SAVE-031]`); `unwrap(text, max_bytes)` is the decode alone;
  `peek(bytes) -> SlotInfo` reads only the envelope and `summary`. Deps
  `flate2` (`rust_backend`, miniz_oxide) and `base64`, both pure Rust.
- `offline` (task 1.8.2) — spec 03 §8, spec 11 §3.7. `simulate(game,
  elapsed_ticks, OfflineConfig { rest_ticks }) -> OfflineReport`, or
  chunked: `OfflineSession::start`, `simulate_chunk(game, max_ticks)`
  (`[SIM-060]`), `report()`, `finish(game)`. The budget is clamped to
  `Settings.offline_cap_hours` (`truncated`, `[SIM-061]`); the session
  sets `GameState.offline` (auto-pick forced on, invites queue,
  `[SIM-042]`), finishes a run in progress (`[SIM-062]`), then
  acknowledges, rests and starts `plan_command(game)`
  (`Settings.offline_plan`: `RepeatLast`, minus a locked modifier
  (ADR-0031) or one content removed (ADR-0035), falling back to what
  `HighestCleared` names when its dungeon is gone or locked or none of its guild
  members is on the roster, five randoms included (ADR-0037, ADR-0025 (2c),
  ADR-0042), | `HighestCleared`) through the
  normal `apply`/`tick`. An `OfflineRecruit` up at session start is
  withdrawn (`policy::withdraw`, `ChoiceWithdrawn`), so the candidate stays
  queued (ADR-0025 (1c)); since issue #65 only an old save could hold one, and
  load withdraws that already (`save::reconcile`). Events are folded
  into the report and dropped; only `OfflineSimulated { report }` is left,
  after that `ChoiceWithdrawn` if there was one. `catch_up_ticks(game,
  last_seen_unix, now_unix)` is the app's clamp (`[SAVE-060]`). Save
  format 2 adds `Settings.offline_plan` (migration `v1_offline_plan`,
  fixture `tests/saves/v2.json`); `Command::SetOfflinePlan` sets it.
  `repeat_last_command(game)` (task 5.3.3) is the `repeat_last` rule alone,
  whatever the plan says: what the snapshot's `repeat.run` carries for the
  app's "Repeat the last run" (ADR-0048 D7), the same function the
  `RepeatLast` plan calls.
  `Command::SetOfflineCap` sets the cap, in `idle_content::tuning::OFFLINE_CAP_HOURS`.
- `harness` (task 1.9.3) — spec 12 §3.5. `start_run(game, dungeon,
  &HarnessParty { faction, level, specs, gear }, modifier)`: the mass-simulation
  harness's way into a run, from `NoGuild` (founding a bare "Harness"
  guild of the party's faction) or `Hub`. All five members are generated
  as run randoms (spec 07 §3.4) at the level base, the first `specs.len()`
  with their given specs (`GenContext.forced_specs`, which skips steps
  1–2 only); `StartRun`'s unlock and queued-recruit checks are skipped.
  Each member then wears the `tuning:gear_presets` set named by `gear`
  (`loot::gear::wear_gear_set`, task 1.1.7, `[TEST-043]`; `starter` keeps
  the generated kit). `HarnessError` refusals change nothing.
- `commands` — `Command` (spec 03 §5, serde, externally tagged like the
  golden files), `CommandKind`, `valid_phases` (the `[SIM-031]` matrix),
  `CommandError` (with `EquipRefusal` for `Equip`). `ChangeSpec` (post-v1)
  passes the matrix and returns `NotYetImplemented { task }`.
- `events` — `Event { tick, seq, kind }`, `EventKind` (grows per system,
  `[SIM-052]`), `EventBuffer::emit` (stamps tick + seq); crate-private
  `mark`/`coalesce` merge one tick's repeated `Damage`/`Heal` per
  (source, target, school) and `ResourceChanged` per unit (`[SIM-053]`).
- `events`, issue #68: `AbilityLearned` (a level-up learned an ability), `AbilityUpgraded`
  (`ApplyBook` raised one a quality step), `CooldownStarted { unit, ability, ready_at }`
  (`abilities::pay` started a cooldown; `ready_at` is the tick the unit's cooldown map holds) and
  `UnitSpawn.abilities` (a party unit's learned abilities and qualities in learn order, empty and
  left out of the JSON for a creature) feed the app's Spellbook and combat hotbar (`[PRES-140]`).
  Books (`[PROG-072]`): `run::rewards` draws one per boss kill at `book_drop_bp` after the phase's
  loot, straight into `Guild.bank` (stacked); `Command::ApplyBook { hero, ability, item }` (hub
  only) spends one on a learned ability below Epic (`progression::abilities`).
- Item ranks (issue #71, spec 08 §3.10): `loot::rank` turns `merged` into a rank along
  `tuning:loot.item_rank`'s doubling steps, no limit (`[PROG-074]`), and scales a ranked item's
  converted stats (`[PROG-075]`). The rank reaches combat through `Member.items: Vec<(ItemKey,
  u16)>` and `stats::gear`, and scoring through `loot::gear::score_ranked` (worn items in
  `upgrade_delta`, auto-equip) and the snapshot's `contributions`.
  `Command::MergeItem { hero, slot }` (hub only, `[PROG-078]`) is the only way copies merge:
  `loot::rank::merge` pours every unquarantined bag copy of the worn item into it (each adds
  `count + merged`) and emits `ItemRanked { hero, item, merged, rank_before, rank, consumed }`;
  no copy is `CommandError::NothingToMerge`.
  `ItemView` carries `merged`, `rank`, `rank_progress: (into, needed)` (`(0, 0)` with ranks off),
  `copies_ready` on a worn item (what a merge would pour in) and `copy_of_worn` on a bag item whose
  def its holder wears (`[PROG-079]`, I71.4).
- `snapshot`: `ItemView.ability_book` is an ability book's quality steps (issue #68, `[PROG-072]`), so a screen tells a book in the guild bank from gear.
- `snapshot`, screens' numbers (task 4.0.5, `[PRES-063]`): `ItemView` has `icon`, `armor_type`,
  `weapon_type`, `raw` (`dps_x100`, `speed_ms`), `contributions` (spec-dependent: the wearer, a
  held item's holder, or each roster hero who could equip a legacy bank item) and `auras` (`lines`
  from `snapshot/aura_lines.rs`). Issue #33: `InventoryView.items` is every roster hero's
  `inventory` (roster order) then the legacy bank; `ItemView.holder` names the hero holding it
  (`None` in the bank), and its `upgrades`/`contributions` are for the holder only (`[PROG-058]`).
  `HeroView.stats` is the `StatBlock` the next fight starts with, by way of `combat::setup::preview`.
  `HeroView.stat_steps` (`StatSteps { base, with_gear }`) is the same at earlier stages: `base` with
  nothing worn and no talents (class table, rarity, traits), `with_gear` adding worn items and their
  on-equip auras; the hero sheet colours a stat above `base` (issue #60, `[PRES-136]`).
  `HeroView.look` is the hero's `CharacterLook` (race display id, class, appearance, worn gear's display ids),
  built by `run::character_look` as `PartyMemberView.look` is: the hub's party stage draws it (issue #19).
  `GuildView` has `history` and `totals`. **A snapshot allocates**: every string, every hero's
  composed stats, every bank item's lines, up to 200 history records. `idle-app` builds one when an
  event or command says something changed, not once a frame (`[PRES-100]`, task 4.2.1).
- `snapshot`, repeat online (task 5.3.3, ADR-0048 D7, `[PRES-112]`): `Snapshot.repeat: RepeatView { on,
  run, stop }`. `on` is `Settings::repeats()` (`repeat_runs`, else `auto_pick`; set by the silent
  `Command::SetRepeatRuns`, a presentation hint like `SetSpeed`); `run` the `StartRun` of
  `offline::repeat_last_command`; `stop` the first `RepeatStop` that holds: `TalentPick` (one up with
  auto-pick off), `BankFull { held, warn }` (the
  heroes' inventories plus the legacy bank over `bank_warn_count`; there is no cap) or `NothingToRun`. A key is presentation's own stop.
- `snapshot` — `Snapshot` and its views (`[SIM-054]`); `combat: CombatView
  { pack, started, atb_full, units: [CombatUnitView { spawn, status, atb, cast,
  xp, auras }] }` is the fight in progress, `None` once `CombatEnded` has gone out
  (task 4.0.2; `tests/combat_view.rs` folds the log against it at every tick);
  `run.party` is `RunStarted`'s party, for a save loaded mid-run, and a spawn's
  `name` and `visual` (`UnitVisual`, `CharacterLook` in `events`) are the sim's
  form of the port's `CharacterVisual`, which `idle-app` copies across (task
  4.0.4, ADR-0047; `tests/party_view.rs`); `run.vitals: [MemberVitalsView { slot,
  name, level, class, hp, hp_max, resource, resource_now, resource_max, dead, xp }]`
  is each member as the next fight would start it (`combat::setup::between_fights`,
  an ended fight's units until the rewards step stores them), for the walk's
  party frames, and `Game::party_vitals` builds it alone for a reader that keeps
  one per tick (task 5.4.1; `tests/party_vitals.rs` holds it to every
  `CombatStarted`); `xp: XpView { xp, next }` is a party hero's XP into its
  level over what the level needs (0 at the cap), `None` on an enemy unit, for
  the party frames' XP bar (issue #3; `tests/combat_view.rs`
  `party_units_carry_their_xp`);
  `progress:
  ProgressView { cleared: [ClearView], modifiers }` lists the clears and
  every modifier `StartRun` accepts (task 1.5.7); whose run-end
  `TalentPick` is pending is `pending_choice.context` (task 1.7.5; the
  1.7.3 `RunView.talent_pick` is gone).
  `run.randoms` is the party's randoms as `HeroView`, in slot order, which is
  the `Invite` choice's accept order, for its cards' traits, and
  `snapshot::aura_lines(content, aura)` is an aura's modifier lines, for a
  boon's card (task 4.5.1; views only, no event moved).
  `run.loot_rolls` (issue #7) is the held boss items in drop order as
  `LootRollView { item: ItemView, rollers: Vec<RollerView { slot, hero, name,
  class, is_guild, upgrade, worn }>, guild_can_roll }`, for the loot pop-up.
  `worn: Vec<WornView { slot, item: Option<ItemView> }>` (issue #11) is, for
  a guild roller, each slot the item would fill or empty and what the hero
  wears there (`loot::equip::replaced_slots`, the slots the upgrade marker
  weighs); empty for a random.
- `rng` (task 1.2.2) — `Rng` (`GameState.rng`): the eight named `Pcg32`
  streams of spec 03 §4 (`Stream`), seeded by blake3 from
  `(root, name, counter)`; `begin_run(run_seed)` reseeds the five per-run
  streams, and `run_seed(master_seed, run_id)` is stored as `Run.seed`
  (`[SIM-020]`). Draws only through `roll_bp`, `range`, `weighted`,
  `shuffle`, each with a `purpose` (`[SIM-021]`); raw `rand_core` draws and
  every way to seed, rebuild, or jump a generator are banned by
  `clippy.toml` outside `rng/` (probes: `tests/lint-fence/rand_*.rs`).
  Saved as stream name → `SavedStream { state, increment }`; loading
  rejects a missing stream or an even increment (`RngLoadError`). Feature
  `sim-trace` records every draw (`drain_trace`, `[SIM-022]`); the trace is
  not saved or hashed. `known_answers` pins the sequences.
- `policy` (task 1.2.3, crate-private) — choices and auto-pick (spec 03 §6).
  Systems call `policy::request(ctx, kind, options, context)`, which allocates the
  `ChoiceId`, pauses a run in progress (`RunPhase::AwaitingChoice`), and
  emits `ChoiceRequested`. `ResolveChoice` (player) and tick step 2
  (auto-pick) both end in `policy::resolve`: `ChoiceResolved { by }`, then
  the kind's resolver from `policy/resolve.rs` (`BoonPick`,
  `EventDecision`, `Vendor` are `run`'s, task 1.5.3; `StarterTrait` is
  `guild::creation`'s, task 1.6.2; `Invite`/`OfflineRecruit` are
  `guild::invite`'s, task 1.6.3; `TalentPick` is
  `progression::talents`', task 1.7.1). Policy
  answers without a payload, so `decision` treats an option its resolver
  rejects without one as greyed out (a full-roster accept, `[GUILD-023]`).
  `facts.offline` is `GameState.offline` (session-only, set by 1.8.2).
  `policy::facts.gold_copper` is the run's coin during a run;
  `roster_full` is roster size ≥ `Guild::roster_cap`. `decide(rules, choice, facts)` interprets `PolicyRule`s
  (`[SIM-040]`): rules come from `Settings.policy` for the kinds the player
  set, otherwise from content `policy_defaults.json` (`rules_for`).
  `SetPolicy` holds each kind's rules to the content check
  (`idle_content::policy::check_rules`: at least one rule, every `prefer`
  fits the kind, bp thresholds ≤ 10000) and refuses the whole policy with
  `CommandError::InvalidPolicy` (`[SIM-003]`, `[SIM-041]`).
  Options carry `OptionFacts` (action, tags, category, risk, weight, gold
  cost, candidate); the game side is `DecisionFacts`. With auto-pick on,
  `tick()` runs only if the policy can resolve the pending choice, so the
  clock never runs past a waiting choice (`[SIM-002]`).
- `stats` (task 1.3.1) — spec 04 §3.1–§3.3. `StatBlock` (seven stats plus
  derived `speed_bp`), `StatAdds` (flat adds plus spirit `regen_bp`).
  `conversion_group(content, spec)` (spec id beats class, `[COMBAT-010]`),
  `convert_item(item, group, table, ranged_basic)` (the only raw-stat
  conversion; every rate per 100 of its source, each term truncated,
  `[COMBAT-011]`; a ranged-slot item's DPS feeds AP only when `ranged_basic`,
  ADR-0041), `basic_attack_is_ranged(content, spec)`,
  `gear(content, spec, items)`, `class_base(class, level)`,
  `creature_base(creature, level)` (authored stats, never scaled; ADR-0011),
  `compose(base, gear, modifiers, tuning)` (adds before multipliers, one
  truncating factor per `StatMult` in list order; `AtbRate` feeds
  `speed_bp`, clamped; `[COMBAT-001]`), and `resize_pool` (`[COMBAT-002]`).
  `abilities::auras::stat_modifiers` builds that talent → trait → item →
  aura list (stacks multiply amounts) and `auras::recompose` caches the
  block on the unit (`[COMBAT-003]`).
- `combat` (crate-private; tasks 1.3.2, 1.4.1) — spec 04. `formulas`
  (§3.5: `damage`/`heal` as pure functions of `Inputs`, rolls passed in;
  `variance_factor`, `crit_chance`, `mitigate`; `[COMBAT-030]`–`[COMBAT-032]`);
  `unit` (`Unit` with `source`, `row`, `base`/`gear` for recomposition,
  merged `gambits`, `basic_attack`, `forced_target`, `cast_targets`;
  `UnitState`, `AuraInstance`, `Combat { units, started, threat }`); `setup::start(ctx,
  party: &[Member], pack, enemy_auras)` (§3.11: party ids then pack ids,
  creature level from `encounter`, permanent auras talents → traits → items,
  run auras (each hero's: a `Member.carried` instance mirrored as the last
  fight left it by `auras::mirror`, its times shifted past the ticks spent out of combat (ADR-0029, task 1.4.10) and those its holder was down (`Unit.down_since`, `auras::thaw_raised`, ADR-0034, task 1.4.11), the rest applied fresh; and `enemy_auras` on every creature their
  `ModifierEnemies` filter takes: all, bosses, non-bosses), pack
  `opening_auras` on the first pack unit, ATB start + `combat` jitter,
  `CombatStarted`, `OnCombatStart`; `[COMBAT-020]`, `[COMBAT-074]`);
  `atb::act` (§3.4 one turn: fill, `AtbFilled` once, select, `pay`, instant
  `AbilityUsed` + resolve or `CastStarted`, cast end on still-valid targets
  or `CastInterrupted`; `CastTimeMod`; stun/sleep/fear freeze;
  `[COMBAT-021]`–`[COMBAT-023]`); `resources` (§3.6: Mana/Energy regen,
  `ResourceRegen`, `ResourceGain` (`[COMBAT-042]`), gear mp5/hp5 every 50 ticks with `HpRegen`, rage from
  damage via `effects::damage`); `gambits` (task 1.4.3, §3.8: `holds`
  interprets every `Condition`, `resolve` every `TargetSelector`, only the
  random selectors draw; `active` is the unit's list now: stored rules,
  replaced while a `GambitOverride` aura is on, plus aura `Gambit` rules;
  `keep_on_expire` for `remove_on_expire: false`; `[COMBAT-070]`–`[COMBAT-072]`,
  `[ABIL-026]`); `select::select` (the walk: condition, unlock level,
  `abilities::ready_in`, selector, targeting fit, `check_in`; basic-attack
  fallback, `[COMBAT-073]`; with `Combat.explain` on, one `select::Trace`
  per selection, `Trace::render` for `run --explain`, `[COMBAT-092]`);
  `setup::Member.gambit_overrides` (`[COMBAT-075]`); `targeting::default_enemy`
  (§3.7 for enemies: forced target, else highest threat above 0, else
  highest armor; party units take the lowest-id enemy, `[COMBAT-052]`);
  `targeting::primary_plus_adjacent` (the primary, then the next `n`
  targetable units in id order, wrapping, `[ABIL-034]`);
  `threat` (task 1.4.2, §3.7: `ThreatTable` per (enemy, party) pair, ≥ 0,
  `drop_unit`; `on_damage` = amount × `threat_bp` × role/`ThreatMod`
  multiplier, `on_heal` = HP restored × `heal_threat_bp` split over living
  active enemies (an inactive party unit adds none), `taunt`, `modify`;
  `flush` emits one `ThreatChanged` per pair whose value differs from the
  last flush's, at the end of the tick, `[COMBAT-050]`, `[COMBAT-051]`);
  `death` (task 1.4.4, §3.9–§3.10, ADR-0017: `resolve` turns 0-HP units
  `Dead` in id order (cast cancelled, bar emptied, threat rows and combat
  auras dropped, then `UnitDied { killer }` (`None` for a sourceless or
  self hit), then `OnKill` / `OnAllyDied` / `OnEnemyDied`); `check` = no
  enemy holding the field (alive, not fled; inactive ones too unless the
  pack entry is `optional`, `[ABIL-060]`) → victory (wins a tie), else no
  hero standing → wipe (`Unit::standing`: alive, not fled, not inactive);
  `finish` emits `CombatEnded { victory, totals }`, fires `OnCombatEnd`,
  clears combat auras, and after a victory restores survivors (a floor)
  and resurrects the dead from tuning + `RestoreMod`, except `NoResurrect`
  ones (spec 06 No Resurrection),
  `[COMBAT-060]`–`[COMBAT-062]`, `[COMBAT-080]`, `[COMBAT-081]`);
  `tick` (step 3b: `auras::tick` → `auras::states` (`WhileAllyBelow`, `[ABIL-028]`) → `resources::regen` → `atb::act` per unit
  in id order → `death::resolve` → `threat::flush` → victory/wipe check
  and `finish`; nothing once `Combat.result` is set; debug
  builds assert cached stats equal a fresh compose, `[COMBAT-003]`) and
  `system` (runs `tick` on `Run.combat`; on a result the run goes to
  `Rewarding` or `Finished(Wiped { at })` at `run::finish::wipe_site`,
  which `run::system` then settles; `Run.combat` stays for the rewards
  step). `Combat.site` is a `FightSite` (Boss/Random/Event). `Run.combat` is `#[serde(skip)]`
  (it holds content keys): the save writes it as id strings
  (`save::combat`), and `state_hash` does not cover a fight in progress.
- `abilities` (crate-private, task 1.3.2) — spec 05. `effects::execute`
  interprets the closed `Effect` set against a `Scope` (caster, targets,
  attacker, school, trigger depth; `[ABIL-010]`, `[ABIL-011]`); damage and
  heal draw variance then crit from `combat` every time (`[COMBAT-032]`),
  apply immunity and absorbs (oldest shield first), report overkill and
  overheal; party damage/heal add threat and `Taunt`/`ModifyThreat` change
  it through `combat::threat`; `Flee` drops the unit's threat rows.
  `Conditional` asks `combat::gambits::holds` (caster as self, the scope's
  first target as the target, no draw); `Summon` returns
  `EffectError::Unsupported { task }`. `auras::{apply,
  remove, absorb}` (stack rules, `unique_group`, instance cap, dispel);
  `modifiers::sum` and its typed queries (`[ABIL-027]`, once per stack);
  task 1.3.3's aura engine: `auras::apply_to` (holder-agnostic core;
  `apply_outside` for run holders, `[ABIL-050]`), `auras::tick` (periodic
  with power snapshot and `scales_with_stacks`, both inherited by a
  `TriggerAbility` its caster casts (task 1.3.6), `OnTick`, expiry with
  `AuraExpired` + `OnExpire`, coalesced per unit; `[ABIL-020]`),
  `attach_permanent`, `end_combat` (`[ABIL-023]`: `Permanent` instances are
  never removed, replaced by a non-permanent `unique_group` aura, or
  counted by the instance cap), `wake` (`Asleep`,
  `[ABIL-060]`), and `triggers::{fire, hp_changed}` (chance, `once`,
  cooldown, `OnHpBelowBp` latch, recursion guard; `[ABIL-024]`,
  `[ABIL-025]`, `[ABIL-061]`);
  `check`/`ready` (and `check_in`/`ready_in` on a shared borrow of the
  fight)/`pay`/`resolve`/`execute` for an ability (`[ABIL-030]`: cost with
  `CostMod`, cooldown with `CooldownMod`, targeting).
- `run` (crate-private, task 1.5.1) — spec 06 §3.1–§3.4. `run::start(ctx,
  dungeon, party, modifier)` (new `RunId`, `Run.seed = run_seed(master,
  id)` + `Rng::begin_run`, `RunStarted`, `SegmentEntered`; `StartRun`
  and `start_command` is `Command::StartRun`: the `[RUN-001]` /
  `[PROG-060]` checks (`unlocked`: faction, `unlock_min_guild_level`,
  `unlock_requires` in `Progress.cleared`; `modifier_unlocked`: an
  `unlock: dungeon_clear` modifier must be in
  `Progress.unlocked_modifiers`, else `CommandError::ModifierLocked`,
  `[PROG-061]`, task 1.5.7), the named
  roster heroes first, `guild::generate::generate_heroes` for the rest
  (`[RUN-002]`), task 1.6.1), leaving the run `RunPhase::Preparing`;
  `prepare` (issue #17, spec 06 §3.11): on the next tick `begin` starts a
  fight of the party alone (`setup::start_preparation`, `FightSite::Prepare`,
  `CombatStarted { pack: "", prepare: true }`, not in `Run.fights`), in which
  `select` takes only `castable` rules (every effect `ApplyAura` of a
  `scope: run` aura) with no basic-attack fallback, `abilities::pay` charges
  nothing, and `death::check` wins once every standing hero is `Ready` on a
  full bar or at `tuning:combat.prepare_max_ticks`, never a wipe;
  `rewards::prepared` keeps its run buffs (`modifiers::store`) and carries
  vitals, pays nothing, then triggers the dungeon's entrance event
  (`events::draw_prelude`, one `prelude_draw` from `prelude_events`, asked as
  any event; an empty table walks on at once) whose answer walks on through
  `run::proceed` (`[RUN-024]`-`[RUN-026]`); `walk::system`
  (one progress tick and its `WalkProgress { index, progress_bp }`,
  `[SIM-053]`, `steps_since_fight` +1 or reset to 0 in an
  `encounters: false` segment, at most one `walk::roll`: min/max/ramp/cap
  from `tuning:run`; `[RUN-003]`–`[RUN-005]`, ADR-0009); `encounter`
  (`pick_pack`: one weighted `encounter` draw among the zone's pack-table
  entries, `[RUN-006]`; `fight`: party as `setup::Member`s with their
  carried `Vitals` and run auras (`modifiers::member`), the modifier's
  `on_enemies` aura on the creatures its `ModifierEnemies` filter takes
  (`final_boss` only in the boss fight at the clear node); `Kind` → `Combat.site` (`FightSite`)
  and `Run.site` (the payload `WipeSite`: random pack, boss node's first
  pack kept by `Kind::BossNext`, an event `Fight` its own event),
  `threat::flush` at the start tick, `Combat.site`/`no_restore`);
  `nodes` (`arrive`: `NodeReached`, `Boss` single or sequence always
  fights, `[RUN-007]`; `Exit` → `finish::settle(Cleared)`; `Chest` rolls its
  table into the bag; `Event` triggers its (or a drawn) event, `Shrine`
  offers a slate, the segment left once answered; `leave` → next
  segment, paying the clear first when leaving the clear node). After a won fight `rewards::system` (task 1.5.2,
  `[RUN-008]`) pays XP → loot → gold for the `Dead` creatures of
  `Run.combat` (pack `xp_mult_bp`/`loot_mult_bp` from `Combat.pack`, the
  modifier's `reward_mult_bp` on XP and coin), counts `Run.kills`, copies
  each hero's HP/resource/dead into `PartyMember.vitals`, drops
  `Run.combat`, starts the next sequence pack (a sequence's kills wait in
  `Run.pending_kills`, `PendingKill`, format 7, and `rewards::pay` pays
  them all after the last pack, each at its pack's multipliers; `settle`
  pays them first on a wipe or abandon, task 1.5.5, ADR-0019; an earlier
  pack's loot is `LootSource::SequenceKill { creature }`, no unit, since
  its fight is over; a `Boss`-classification kill whose own table gave no
  Uncommon+ equipment then rolls the run dungeon's `boss_loot_floor` once at the
  same source and multipliers, `[PROG-062]`, issue #50), else the offer step (task 1.5.3, spec 06 §3.5: a boon slate
  after a boss, `[RUN-010]`, or on a `boon` roll, else an event on an
  `event` roll) and `run::proceed` (the rest of an event outcome, then the
  walk, leaving the node's segment when done). Task 1.5.3: `boons`
  (`slate`: weighted `boon` draws with category balancing, no third of a
  category, cursed fill/replace, `[RUN-009]`; `offer` → `BoonPick` +
  `BoonOffered`; `resolve` puts the boon's aura and downside on
  `Run.run_auras` through `auras::apply_outside`, `BoonTaken`, Skip pays
  `skip_gold_copper`, `[RUN-011]`); `events` (`draw`, `trigger` →
  `EventTriggered` + `EventDecision` with greyed options, `[RUN-012]`;
  `resolve`: cost, one `event` draw among the outcomes, `EventResolved`,
  primitives queued on `Run.outcome_left` with their event and run by
  `continue_outcome`, `[RUN-013]`; the `Vendor` choice and
  `resolve_vendor`: `ItemBought`, then the item's `on_use_aura` on the
  party as a run aura, never bagged, ADR-0027; an item another purchase cannot add a stack to is greyed: `refresh`/`ignore` once the run's list holds its aura, `add_stack`/`add_stack_refresh` at `max_stacks`, ADR-0036, ADR-0038); `modifiers` (`add` to a run aura list;
  `add_run`/`add_member` also apply the stack rule to what members carry;
  `party`/`member`/`enemies` auras for combat; `store` writes each
  member's run aura state after a won fight into `PartyMember.carried`
  (frozen at the fight's end, `Combat.ended`, or for a hero still down at `Unit.down_since`, as `CarriedInstance.at`; only one the fight used up, `Unit.spent` = a drained shield or an expiry, is carried as gone; one dispelled, removed or replaced by another of its `unique_group` gets no entry, so it comes back fresh unless the replacing aura is carried too, ADR-0029; a `Run`-scoped aura cast in the fight joins the member's own list, so party buffs are cast once per run, task 1.4.7) and `carried` hands it to the next, spec 04 §3.11 step 2, task 1.4.5; `member` puts the run's then the member's list through the stack rules and `unique_group`; `rewards` = modifier
  `reward_mult_bp` with the party's `RewardMod`s, `encounter_rate_bp`
  from `EncounterRateMod`, `[RUN-014]`). `setup::preview` builds a
  member's hero unit for between-fight HP (`PartyHpChanged`). `rewards::drop_table` + `gold`
  put a table's drops in `Run.loot_bag` (`ItemInstance`s, `LootDropped`),
  use a consumable instead of bagging it (`ConsumableUsed`, then
  `RunAuraApplied` per item, ADR-0036),
  and put its coin in `Run.gold_copper` (`GoldGained`); the clear chest uses
  them too. `rolls` (issues #7, #12, spec 08 §3.7 "Boss loot rolls",
  `[PROG-053]`–`[PROG-057]`): after a boss reward phase `hold` moves the drops
  some member can wear (`eligible`: `check_equip` in the home slot) from the
  bag to `Run.loot_rolls` and announces them in one `LootRollsHeld` (drop
  order, none when nothing is held; issue #15); `ask_next` asks one `LootRoll` per item (Need and
  Greed, enabled only if a guild hero may roll; Pass); `resolve` lists each
  eligible random's `upgrade_choice` (Need if `upgrade_delta` says the item is
  an upgrade for it, else Greed) and the guild heroes' answer: on Need each
  guild hero's own `upgrade_choice` (issue #18), on Greed Greed, none on Pass,
  draws `1..=100` on the `loot_roll` stream for the Need rollers, or the Greed
  rollers if nobody Needs (`LootRollEntry.roll` is `None` for a beaten Greed),
  `winner` takes the highest (a tie the earlier slot), emits `LootRolled`
  (with the guild's `LootRollChoice`), bags
  a guild win bound to its winner, or an unrolled item bound by `assign`
  (`LootRolled.assigned`; a random's win leaves the run), then the
  next roll or the boss's offer step; `release` bags what is still held at
  run end. `assign` (issue #33, `[PROG-059]`) is the quiet roll for a drop
  no one won: the run's guild heroes Need an upgrade they can wear, else
  Greed what they can wear, else all Greed; the Need group (else the Greed
  group) draws `1..=100` on `loot_roll` (label `loot_assign`); randoms never
  take part, and a party with no guild hero draws nothing. Task 1.5.4, `finish` (spec 06 §3.4, §3.9, ADR-0004,
  ADR-0021): `clear_index` (`clear_at_node`, else the last boss node);
  `clear` once (`Run.cleared`, `DungeonCleared`, `record_clear` into
  `GameState.progress` (`ClearRecord { count, best_ticks` to the clear
  node`, first_tick }`; on a first clear each new `unlocks_modifiers`
  entry with `ModifierUnlocked`, `[PROG-061]`, task 1.5.7; then
  `DungeonUnlocked` for each dungeon the clear opened, `run::locked` /
  `run::emit_unlocked`, `[PROG-060]`, task 1.5.8), `clear_xp` per member by
  `progression::clear_xp`, the clear chest and coin); `tally` adds each
  fight's party totals to `PartyMember.totals`; `settle(outcome)` drops
  what is in flight (offer, queued outcome, bonus loot, sequence, pending
  run choice), assigns every unbound bag item (`LootAssigned` each, bag
  order) and moves each into its bound hero's `Hero.inventory` (an item
  with no roster hero to hold it, as in a run of five randoms, leaves with
  the randoms; run loot never enters `Guild.bank`, issue #63), coin
  to the guild (`[PROG-051]`, `[PROG-058]`), guild XP (`clear_guild_xp` if `Run.cleared` else
  `wipe_guild_xp`, × the modifier's `reward_mult_bp`, `GuildXpGained`,
  `GuildLevelUp` along `guild_xp_curve`, each followed by `DungeonUnlocked`
  for the dungeons its level opened), the streak (+1 / 0), a
  `RunRecord` into `Guild.history` (capped at `history_max`) and
  `Guild.totals`, then `RunFinished { outcome, summary }`
  (`[RUN-015]`, `[RUN-016]`, `[RUN-020]`); `abandon` ends a fight in
  progress as a wipe then settles `Abandoned` (`[RUN-019]`);
  `acknowledge` drops the run (`[RUN-017]`). `summary_next` then asks the
  summary's questions: each run-end `TalentPick` in turn, then for a
  `Cleared` run `guild::invite::offer`; `settle`
  writes each guild member's level, XP and talents back to its roster hero
  and adds the run to its `Hero.lifetime` (runs, clears on `Cleared`, the
  party's kills, its own damage/healing/taken/deaths; spec 07 §3.9). `Run.party` is `Vec<PartyMember>` (`hero: Hero`,
  an owned copy, `is_guild`, `guild_hero()`, vitals, run auras, the
  `carried` run aura state (`CarriedAura`, format 4), totals;
  task 1.6.1). `policy::facts` fills
  `party_roles` and `party_avg_hp_bp` from it.
- `progression` (crate-private, task 1.5.2) — spec 08 §3.1–§3.2.
  `kill_xp(tuning, hero_level, XpKill { level, class, creature_mult_bp,
  pack_mult_bp }, run_mult)` (`CreatureDef.xp_mult_bp` after the class,
  ADR-0019)
  (integer division per step, gray scale soft..hard, `[PROG-001]`);
  `gain` (overflow carries over several levels, talent-tier levels push
  `Hero.pending_talent_tiers`, XP at/reaching `level_cap` is
  discarded); `award` emits `XpGained` per level crossed (first carries
  the amount; `amount: 0` at the cap, `[PROG-002]`/`[PROG-003]`) and
  `TalentTierUnlocked`; `award_kills` gains a fight's kills one by one
  (each at the level reached so far) and emits one such set. The counted
  `amount` leaves out what was discarded past the cap; the formula
  saturates on absurd tuning. XP sits on the member's `Hero.xp`.
  `progression::abilities` (issue #68, spec 05 §5.3): `roll_start` (spec
  07 §3.4 step 11, after the name, on the `ability` stream: `start_count`
  plus one per `learn_levels` entry reached, the first from the spec's
  `core`, the rest uniform over the pool less what is known, each with a
  quality by `quality_weights_bp`), `refill` (load) and `learn_at` (the
  level-up step); `award` / `award_kills` emit `AbilityLearned { slot,
  hero, ability, quality }` after the level's `XpGained` /
  `TalentTierUnlocked` (`[PROG-071]`). A mission level-up learns too, with
  no event (as its talent tiers). `HeroView.abilities` shows the list.
  `progression::talents` (task 1.7.1, §3.3): `Hero.talents` is
  `Vec<TalentPick { tier, talent }>` in pick order; `pick_command`
  (`Command::PickTalent`, hub only: roster hero, talent exists, same spec,
  tier pending, else `NotInRoster` / `UnknownContent` /
  `TalentNotOfSpec` / `TalentTierNotPending`, `[PROG-010]`); `grant`
  spends the tier and emits `TalentPicked { hero, talent, tier }`;
  `offer_next` asks a run-end `TalentPick` (auto-pick on, or offline) for
  the first roster hero with a pending tier (the run's guild members in
  slot order, then benched heroes in roster order), one option per
  talent of the tier with the spec's default talent first, the run
  holding `RunOffer::Talent { hero, tier, talents }` (`[PROG-012]`) and
  the choice carrying `ChoiceContext::TalentPick { hero, tier }`.
  `assign_random_defaults` gives a random that reaches a tier mid-run its
  spec's default talent at once (spec 07 §3.4).
  Combat realizes picks (`[PROG-011]`): aura talents are permanent auras
  (`setup`), and `setup` drops rules using an ability a spec talent grants
  (not in the kit) unless that talent is picked. The snapshot's `HeroView`
  lists `talents` and `pending_talent_tiers`. Tests:
  `src/progression/talent_tests.rs` (with the `tests/packs/talents` layer).
- `loot` (crate-private, task 1.5.2) — spec 08 §3.7. `roll(content, rng,
  table, loot_mult_bp) -> Vec<Drop>`: group 0 independent, each group N
  one `roll_bp` against the running sum of its explicit chances then a
  uniform equal-chance pick, references to `max_ref_depth`, counts
  uniform and capped at `max_stack`; as vmangos (ADR-0019, task 1.5.5) a
  reference rolls on its own whatever its group and is processed `count`
  max times (a grouped one only its group of the table), and the
  multiplier (capped at 10000) scales only entries that roll on their
  own, never a group's weights; `coin` (uniform, × multiplier, top table only). `loot` stream
  only (`[PROG-050]`). Tests: `src/loot/tests.rs` over the
  `tests/packs/loot` layer (weights within tolerance, counts, coin,
  multiplier cap, stream isolation), `src/progression/tests.rs` (formula
  grid, carry, cap).
- `slot_fits(kind, slot, class)` (`lib.rs`, issue #26): `loot::gear::fits`, the spec 08 §3.4 slot
  table, public so a screen narrowing gear to a slot asks the sim's rule (`[PROG-021]`).
- `loot::gear` (task 1.6.1) — spec 08 §3.4, §3.6. `fits`/`can_equip`
  (slot, level, armor/weapon proficiency, class mask; no bank checks),
  `score` (converted stats, ADR-0041's ranged-slot rule included,
  · `stat_weights` + ilvl × `ilvl_weight`, `[PROG-040]`), `roll_random_gear` (starter kit per `starter_slots`:
  weapons always, else one `hero_gen` fill roll; best score among the
  band's lowest quality tier, Rare/Epic upgrade their first
  `rarity_gear_upgrade_slots` slots that have a higher tier one tier up;
  with both hands listed, the best two-hander against the best one-hander
  + off hand, `score(2h)` vs `score(mh) + score(oh)`, each in the main
  hand's quality tiers, task 1.6.4;
  instances owned by the hero, `[PROG-042]`). Tests: `src/loot/gear_tests.rs`
  over the `tests/packs/gear` layer (and `tests/packs/gear_2h`, `tests/packs/gear_tier`). `check_equip` returns the first
  failing §3.4 rule (`EquipRefusal`); a consumable (`on_use_aura`) is never
  equipment. `wear_gear_set` (task 1.1.7, spec 12 `[TEST-043]`, harness
  only): optionally strips the kit, then wears the set by the §3.6
  auto-equip rule with the set as the bank (per slot in §3.4 order the
  best-scoring equippable item that beats the slot's; the hands as one
  step, two-hander vs `score(mh) + score(oh)`; a displaced kit item may
  fill a later or paired slot; each item once); no RNG.
- `loot::equip` (task 1.7.2, issue #33) — spec 08 §3.4, §3.6, §3.8, on each
  hero's own `Hero.inventory` (`[PROG-058]`). `Equip` (roster hero, an item
  in that hero's inventory, or an unbound (or its own) item in the legacy
  bank, which it takes and binds, else `ItemNotHeld`; §3.4 rules; target slot =
  first empty slot the kind fits, else the lowest-scoring one, earlier on a
  tie, which is the slot the upgrade marker scores; the off hand is closed
  under a two-hander; a two-hander sends both hands back to the inventory,
  `[PROG-021]`, `[PROG-022]`; `ItemUnequipped` per displaced item then
  `ItemEquipped`; binds to the hero), `Unequip` (into the inventory),
  `SellItem` (found on any roster hero, else the legacy bank; `sell_price ×
  count` to guild gold, `ItemSold` + `GoldGained`), `DestroyItem`
  (`ItemDestroyed`). `auto_equip` (off by default since issue #33; run end
  in `run::finish::settle` when `Settings.auto_equip`: each hero picks from
  its own inventory, run guild members then the bench, slots in enum
  order, hands as one step comparing `score(2h)` with `score(mh) +
  score(oh)`, passes repeated until nothing changes so it is idempotent,
  `[PROG-041]`). `upgrade_delta` feeds the snapshot's `ItemView.upgrades`;
  `HeroView.equipment` and `InventoryView.items` carry `ItemView`s.
  Tests: `src/loot/equip_tests.rs`.
- `guild` (crate-private, task 1.6.1) — spec 07. `generate::generate_heroes(
  content, rng, ids, GenContext, count)`: spec 07 §3.4 steps 1–10 from the
  `hero_gen` stream only (role fill tank → healer → DPS, issue #42,
  spec by `gen_weight`, race uniform, level base ± `level_jitter` clamped
  to the dungeon, rarity, racial + rarity traits by pool/filter/exclusive
  group, starter gear, appearance (gender first, then each field in that gender's ranges, `[GUILD-032]`), name with the 8-try + suffix rule (the suffix replaces trailing letters at
  `name_rules.max`, ADR-0022);
  default talents up to the level; `Origin::Random { run }`;
  `[GUILD-003]`, `[GUILD-010]`–`[GUILD-015]`). The rarity multiplier is the
  permanent aura `aura:rarity.<rarity>` that `combat::setup` attaches
  first (`[GUILD-014]`). `state::Hero` (spec 02 §4.2: id, name, race,
  class, spec, faction, level, xp, rarity, traits, gambit overrides,
  talents, pending tiers, `equipment: BTreeMap<Slot, ItemInstance>`,
  `inventory: Vec<ItemInstance>` (issue #33, guild heroes only),
  appearance, `Origin`, `HeroStats`); `Guild.heroes`. Tests:
  `src/guild/tests.rs` (10 000 parties, seed-1 pin in `golden_seed1.txt`,
  name exhaustion, rarity aura, `StartRun`).
- `guild::creation`, `guild::roster` (task 1.6.2) — spec 07 §3.2, §3.3,
  §3.8. `CreateHero` validates race/class/spec (`ClassNotAllowed`,
  `SpecNotOfClass`), the name (`name_rules`, `InvalidName`) and appearance
  (`InvalidAppearance`, against the ranges of the hero's gender), then founds `"<Name>'s Company"` with the race's
  faction and a `Created`, Rare hero at `starting_level` (racial, pending
  talent tiers, a Rare starter kit stamped run 0), emits `HeroCreated`,
  and asks `StarterTrait` over up to 3 `common` traits (filter, weight,
  no replacement, `hero_gen`); the slate is `Guild.offer:
  HubOffer::StarterTrait`; resolving emits `TraitGained`. `level_for` /
  `roster_cap` (`[GUILD-005]`, also `Guild::roster_cap`, the snapshot's
  `GuildView.roster_cap`). `DismissHero` (`CannotDismissCreated`; its
  equipment and inventory destroyed, `ItemDestroyed` each, issue #33 D3 (b);
  `HeroDismissed`); `RenameGuild` (`guild_name_rules`,
  `GuildRenamed`). The snapshot's `HeroView` lists the roster heroes.
  Tests: `src/guild/roster_tests.rs`.
- `guild::invite` (task 1.6.3) — spec 07 §3.6, §3.7. `offer` (end of
  `settle` on `Cleared`, `[GUILD-021]`): `InviteOffered { run, candidates }`
  then an `Invite` choice, one accept option per random in slot order
  (`OptionFacts.candidate`, `requires_dismiss` when the roster is full),
  offline also one queue option each, then Decline (an `Invite` left up
  online gets them when an offline session starts); the summary waits
  (`FinishedChoice`). `RunOffer::Invite(Vec<InviteOption>)` maps options.
  Accept with a full roster needs `ChoicePayload::Dismiss` of a
  non-created roster hero (`RosterFull`, `NotInRoster`,
  `CannotDismissCreated`, `[GUILD-022]`); the recruit keeps its hero id,
  becomes `Origin::Recruited`, gets the run in its lifetime and
  `recruited_tick`, the `RunRecord.recruited`, `HeroRecruited`. Queue
  pushes a frozen `Candidate` into `Guild.pending_invites`
  (`CandidateQueued`; over `pending_invites_max` the oldest goes,
  `CandidateDropped { Overflow }`, `[GUILD-024]`). The queue never blocks
  anything (issue #65, `[GUILD-054]`): `Command::AnswerCandidate { hero,
  accept, dismiss }` (hub, `[Hub, HubChoice]`) answers any queued candidate,
  checked first (`UnknownCandidate`, `UnexpectedDismiss`, `RosterFull`, and
  `roster::check_dismiss`, `DismissHero`'s rules, for the dismiss); `StartRun`
  never refuses for it. `hub` (tick step 5) and `StartRun` run `auto_triage`:
  with auto-pick on, online, each queued run candidate is answered by the
  `offline_recruit` rules at once (an `OfflineRecruit` raised and resolved by
  policy in the same step, never left pending); a mission recruit is left to
  the player (`[GUILD-053]`); with auto-pick off nothing is asked. Accepting
  drops its run's other candidates (`SameRunAccepted`, `[GUILD-025]`),
  rejecting drops it (`Rejected`). A save holding an `OfflineRecruit` from
  before issue #65 loads with it withdrawn. Queued names count as
  taken for new randoms. `GuildView.pending_invites` lists the queue.
  Tests: `src/guild/invite_tests.rs`.
- `guild::missions` (issue #61, tasks I61.3, I61.4) — spec 07 §3.10. The tick
  system `missions` (between `run` and `hub`) redraws `Guild.mission_board`
  when due: the eligible `board_always` defs first with no draw, then up to
  `board_size` offers by `board_weight` without replacement on stream
  `mission` from the other defs at or below the top roster level
  (`MissionBoardRefreshed`, `[GUILD-048]`; a start keeps a `board_always`
  offer, `[GUILD-049]`), then finishes every mission with
  `now >= ends` in id order: one `roll_bp(mission_outcome)` against
  `mission_odds`, XP (`xp_bp_of_level` of each hero's `xp_next`, scaled by
  the outcome, through `progression::gain`), gold (`copper_per_level` per
  hero times level, scaled, to `guild.gold_copper`, not the run totals),
  then, unless it failed, items into `guild.bank` unbound (the `loot` table
  rolled with `Stream::Mission`, and the gear pick `loot::gear::
  mission_gear_pool`, each twice on a critical; `[GUILD-047]`) and a recruit
  (five randoms by `generate_heroes` with `level_range [min_level,
  level_cap]` and `Origin::Mission`, one kept by `mission_recruit`, queued by
  `invite::queue` with no source run; `[GUILD-045]`), and last
  `MissionFinished` (`[GUILD-042]`, `[GUILD-043]`, `[GUILD-046]`).
  `CandidateQueued.run` and `HeroRecruited.from_run` are `None` for a
  mission recruit; accepting one keeps `Origin::Mission`, removes no
  sibling and marks no run record. `StartMission` (on the board, hero count, roster,
  busy, level; takes the offer, `MissionStarted`, `[GUILD-040]`) and
  `RecallMission` (no draw, no reward, `MissionRecalled`, `[GUILD-044]`) in
  `Hub`/`HubChoice`. A busy hero (`Guild::mission_of`) is refused by
  `StartRun` and `DismissHero` (`HeroBusy`) and skipped by offline plans
  (`[GUILD-041]`). `idle_sim::mission_odds` is the read-only odds for the
  Missions tab (`[ARCH-040]`), and `Game::mission_odds` the same on a
  game's own state, for a reader that may not hold it; `GuildView.mission_board`/`missions` and
  `HeroView.busy` carry the state. INV-MISSION in `invariants`.
  Tests: `src/guild/missions_tests.rs`, `src/offline/tests.rs`
  (`offline_plans_skip_busy_heroes`, `a_mission_finishes_during_offline_catch_up`).
- `hash` — `Digest` (`blake3:<hex>`), `canonical_json` (object keys
  sorted explicitly, so serde_json's `preserve_order` cannot change a
  hash), `digest`, `event_hash`, and `EventHasher` (the same digest one
  event at a time) (`[TEST-020]`).
- `replay` (task 1.9.1) — spec 03 §9, spec 12 §3.4. `Script { name,
  content_hash, seed, commands: Vec<(Tick, Command)>, offline: Vec<(Tick,
  u64)>, ticks, expect }`;
  `run(content, script, observe)` applies each command once `now()`
  reaches its tick, before the tick, for `ticks` ticks (a tick's commands
  in script order; one listed out of tick order does not block the rest),
  then plays each offline catch-up (`(tick, elapsed_ticks)`, 1.9.4)
  through `offline::simulate` once `now()` reaches its tick (its runs set
  the outcome via `last_run_outcome`), and returns `Outcome { event_hash, state_hash, outcome, results,
  events }` (`results[i]` is `None` if command `i`'s tick was never
  reached);
  `check(content, golden)` → `Status::{Match, Mismatch, Stale}`
  (`[SIM-070]`, `[TEST-030]`, `[TEST-031]`). Goldens:
  `tests/golden/*.json`, the `[TEST-032]` set (1.9.4): RFC seeds 1 and 6
  clear, seed 2071 wipes; WC seed 1 clears, 449 wipes; DM seed 2 clears, 1
  wipes; `rfc_offline_seed6` (one hour offline), `rfc_invite_seed1`
  (auto-pick off, the invite accepted by `ResolveChoice`),
  `rfc_pause_seed1` (auto-pick off, paused at a boon pick), `hub_seed1`
  (trait, talent, equip, sell; no run), each listed in `tests/golden.rs`, which also checks that every fresh golden's commands all apply, its offline catch-up plays runs and the hub script talents, equips and sells (review 1.9.4); `just golden` runs them, `just test-wasm`
  also as wasm, `just golden-update <name>|--all` re-records them.

Property tests (spec 12 §3.1, `[TEST-011]`, task 1.2.4):
`tests/prop_commands.rs` generates scripts over the `[SIM-031]` matrix
(commands of every kind with valid and missing ids, ticks, hand-played runs)
from a generated master seed; every rejected command leaves the state hash
unchanged and emits nothing, `WrongPhase` matches the matrix, a paused tick
is a no-op (`[SIM-002]`), and the concrete commands replay from JSON to
equal hashes. A sweep step sends one command of every kind in a row
(optionally after ticking into `Walking`, `InCombat` or `Rewarding`), and
the test asserts the scripts sent every (kind, phase) pair the matrix
rejects, had a command accepted in every phase, sent each kind accepted and
rejected, and refused creations by content (`ClassNotAllowed`), not only by
name or look. A tick that leaves a choice pending must be a no-op whether
auto-pick is on or off, and a sim panic is caught so the case shrinks.
256 cases from a fixed runner seed; `PROPTEST_CASES=4096` for the nightly
run (a malformed value fails rather than falling back; a small count fails
the coverage asserts). The `proptest` dev-dependency is
built `default-features = false, features = ["alloc", "no_std"]` so neither
getrandom nor fastrand enters the graph (the entropy fence reads
`Cargo.lock`, which does not separate dev-deps). That build brings rand
0.10 without `std`/`thread_rng` into the test target, so clippy warns that
nine `rand::*` paths in `clippy.toml` do not resolve there: those functions
are compiled out, so nothing is unbanned (the bans resolve again if a
feature brings them back).

Tests: `src/rng/tests.rs` (isolation, per-run reseed, known answers, helper
bounds and spread; `just test` also runs them with `sim-trace`), `src/policy/tests.rs` (default rule semantics per spec 06/07, totality on
fuzzed choices, player and auto-pick resolution), `src/stats/tests.rs` (spec 04
conversion and composition examples, adds-before-multipliers property),
`src/combat/formulas.rs` (one table row per §3.5 step), `src/abilities/tests.rs`
(each effect on a synthetic combat, against content/base plus the
`tests/packs/effects` layer; HP-bounds property over 3000 random hits),
`src/abilities/tests/engine.rs` (aura engine: periodic, expiry, triggers,
boss phase by aura, coalescing, recomposition, scopes),
`src/combat/tests.rs` (task 1.4.1 over content/base plus the
`tests/packs/combat` layer: the hand-computed 1v1 timeline, setup order and
values, ATB periods and haste, casts, cast-time mod, fizzles, stuns, regen
and payouts, every base pack fighting 600 ticks, the tick-table hookup;
task 1.4.3's `gambit_tests`: one table row per condition and selector, the
random selectors' single draw, skip reasons and the rendered trace, the
fallback, targeting shapes, player lists, aura `Gambit`/`GambitOverride`,
`Conditional`, and a fuzz that every spec list and every content creature
always picks a legal action; task 1.4.4: wipe ends the run, resurrection
and restore values, `RestoreMod`, tie → victory, death order and
triggers, fled and unwoken units, the boss wipe site, `NoResurrect`
`dead_ally` targets, and every base pack fight ends; review of 1.4.4:
non-optional inactive enemies hold the field, `NoResurrect` heroes stay
dead, a sourceless burn names no killer; task 1.5.1: `no_restore`;
task 1.10.5's `tests/kits.rs`: every spec at level 25 in `bracket_blue`
uses every kit ability against the `pack:test.training` /
`pack:test.sparring` training packs, and the triggered heals and procs
(Vampiric Embrace, Devouring Plague, Drain Life, Seal of Command, Holy
Shield, Nature's Grace) do what their notes say),
`src/run/tests.rs` (task 1.5.1: roll bounds over 10 000 walks, RFC trash
fight rate ≈12.5 over 2000 runs, ADR-0009 reset, same run seed → same
encounters, zone packs and segment/node events, boss nodes, a fight on a
segment's last tick, vitals carry-over, boss sequences, policy party
facts, every seeded real-combat RFC run terminates),
`src/run/roguelike_tests.rs` (task 1.5.3, `tests/packs/run` layer:
slates over 5000 draws never duplicate, hold three of a kind, or go
above the tier, cursed on ≈`cursed_offer_chance_bp`; taken/stackable/role
filtering; boon auras reach every hero, stacks and `RewardMod`; Skip coin;
boss wins always offer, random wins at ≈`offer_chance_bp`; greyed options
refused; every outcome primitive, cost and the vendor; every event option
in content resolves; auto-picked RFC runs finish), `src/tests.rs` (matrix in every phase, pause, system order,
snapshot purity, autosave), `src/save/tests.rs` (task 1.8.1: round trip
of a populated mid-fight game, a mid-fight load plays on identically,
no autosave due after load, a newer save refused, the migration chain,
quarantined items, dropped talents, core content missing, a run abandoned
for a missing dungeon or creature), `tests/saves.rs` (every fixture
loads; the current one round-trips), `tests/determinism.rs` (same script → same
hashes, invalid command → unchanged hash), `src/replay/tests.rs`
(streamed event hash, script round trip, golden statuses, the trace
changes no hash), `tests/golden.rs`. `just test-wasm` runs
`tests/determinism.rs` natively and as `wasm32-wasip1` under Node
(`tests/wasm/run-wasi.mjs`) and diffs the printed hashes (`[ARCH-064]`).
