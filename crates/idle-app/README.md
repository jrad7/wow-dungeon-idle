# idle-app

The game: a Bevy app over the deterministic sim and the renderer port. It plays events and reads
snapshots, and decides nothing (`[ARCH-040]`).

- **Specs:** 01 §4.5, 10. ADRs 0002, 0006, 0007, 0047.
- **Depends on:** `idle-sim`, `idle-content`, `idle-render`, `idle-render-stub`, and
  `idle-render-wenilla` behind `renderer-wenilla`. Bevy at wenilla's version and features.
- **Must not depend on:** any `benilla-*` or `wenilla*` crate directly (`[ARCH-030]`, `just deny`).

Phase 4 built it, from task 4.1.1's skeleton (the states of spec 10 §3.2, a script to drive them) to
task 4.9.1: boot, the main menu and hero creation, the hub's Guild Hall, Heroes, Guild bank, Recruits,
History and Settings tabs (Settings also over the main menu), the walk and the fight on the stub and on
wenilla, natively and in a page, choices, the run summary, saves, export and import, and the offline
report. The fatal error is a line of text with its reason, beside the diagnostics panel.

| Module | Holds |
|---|---|
| `config` | Flags and environment natively, one query string in a page (`[PRES-014]`, spec 10 §3.11). Pure, so tests need no process or page |
| `boot` | `Boot`: the content pack and the paths, from a folder natively, fetched by `index.json` in a page and held to native's hash (`[ARCH-064]`) |
| `page` | `say!` and `say_err!`, which reach the console in a page; `idle:scene-up` and `idle:fatal` for `web/boot.js`; the page's clock |
| `states` | `AppState`, `RunState`, `Stage`, `StateTrace` (`[PRES-001]`) |
| `session` | `Session`, the one door to the sim. Its `Game` is private (`[PRES-050]`). It keeps the game's `last_seen_unix` (the save's, then every encode's) and plays an offline catch-up over frames (`begin_catch_up`, `catch_up_chunk`, `finish_catch_up`); `simulate_offline` plays one in a go, for tests and shots |
| `offline` | The clock check, the catch-up a slice of each frame, the offline report screen, and a page's return from hidden (`[PRES-004]`), below |
| `player` | Holds the timeline to the states and turns events into state changes: the dispatch of each event the timeline releases |
| `player::pacing` | The sim's budget, the lead, seq spreading, beats, catch-up, speed (spec 10 §3.4). No Bevy |
| `player::frames` | `Frames`: `snapshot().combat` as of the tick on screen (`[PRES-023]`), and the next tick's |
| `player::skip` | `Control`: the pause and the skip |
| `player::controls` | `Space`, `1–4`, and the bar: speeds, skip, Abandon with a confirm, *Paused* |
| `hud` | Party and enemy unit frames over a fight, drawn from `Frames` (`[PRES-040]`) in the HUD style (`[PRES-047]`, issue #6), and the party buff row under the party frames, headed "Party Buffs" (`PartyBuffFrame` holding the heading and `PartyAuraRow`, `[PRES-117]`, issue #13) |
| `hud::model` | What each frame says, with no Bevy: pools, XP, cast, auras; the party's shared untimed buffs lifted off the frames into `HudFrames.party_auras`; the walk's party frames (`walk_frames`) |
| `hud::hotbar` | The combat hotbar under each party frame (issue #68, `[PRES-140]`): `slots` (no Bevy) gives a button per learned ability in learn order from the frame's `UnitFrame.abilities` (the view's `UnitSpawn.abilities`), its quality, the cast being lit (the frame's cast) and the shade while the hero is down; `Cooldowns` keeps each cooldown's end from `CooldownStarted` (cleared by `CombatStarted`), so a button cools until `ready_at` with a shrinking sweep and its whole seconds left. `take_hotbar` reads dispatch's events, `draw_hotbar` fills the `HotbarRow` each party frame leaves, a row under the frame in both themes (issue #69): its button `side` (`HudMetrics::hotbar_icon`, Native 36 and Flat 32 at full size) and gap times the fitted party scale, counted in the party block; in Native starting under the spec icon, in Flat under the cast slot. On the walk the row stands too, from `MemberVitalsView.abilities`, every button ready (`cooldowns_for`). Each button carries `ability_tooltip` with its quality; Native's rim is the client's `UI-Quickslot2`. A save loaded mid-fight shows no cooldown until the next one starts. A button pops and wobbles for `HOTBAR_POP_SECS` of real time when its hero's `CastStarted` or `AbilityUsed` for it is released (`Pops`, `pop_at`, a `UiTransform` on the button with `ZIndex(1)` while popping, so layout does not move; none while the hero is down, on the walk, or on catch-up/skip; issue #70, `[PRES-141]`) |
| `hud::meter` | The damage meter (`[PRES-045]`, issue #4): `DamageMeter` sums the party's damage from released events, ranked `rows()`; the ticker panel's `LogTab`, the meter's smooth bars and the header strip's clock (`[PRES-047]`) |
| `choice_ui` | Every `ChoiceKind` on screen (`[PRES-051]`): `layout` with no Bevy, `screen_of`, `spawn_layout`, `Run::Choice`'s overlay |
| `summary` | `Run::Summary`: what the run did, from `RunTally`, the run-end choice panels, Continue |
| `repeat` | "Repeat the last run" online (ADR-0048 D7, `[PRES-112]`): the summary's 5 s `Countdown` (pure, tested per stop), its line and switch, and the hub's `StartRun` of `Snapshot.repeat.run` |
| `render` | The renderer resource, the one reader of its events (`Rendered`, `AssetFailures`), and the run's interior (`[PRES-003]`) |
| `scene` | The run's 3D and what goes with it: the loader, the paths, the boss banner. Scoped to `AppState::Run`. `Run::Loading` aims the camera at the walk's start before the interior is asked for, as the engine loads around the camera (issue #22) |
| `scene::walk` | The walk scene, events in and port calls out, with no Bevy (spec 10 §3.5) |
| `scene::combat` | The fight, events in and port calls out, with no Bevy (spec 10 §3.6): rows, swirl, clips |
| `tables::anim` | An ability's `anim` and the unit's hands to an `AnimationId`, and a spec to its row (§4) |
| `tables::fx` | Spell and aura visuals by id (`[ABIL-033]`): an ability's own `visual.spell_visual`, an aura that of the first ability applying it with one, else `school:<school>` |
| `diagnostics` | The `F3` panel (`[PRES-080]`): `Report` and its text, *Copy diagnostics* |
| `clipboard` | Text to the system's clipboard, with no new crate. A headless run holds it instead |
| `screens` | The handlers between states, the boot and fatal-error lines, `Intent`, and the command path (`[PRES-111]`) |
| `splash` | The splash overlay at launch and `MenuArt`, the loading screen it and the menu show (`[PRES-132]`) |
| `menu` | `MainMenu` (`[PRES-133]`): the splash's picture behind a Saves window of slot rows read by `peek`, one picked (`MenuPicked`); the pick's Export and Delete; New (asking first over an autosave), Import, Settings; Enter game; the version |
| `saves` | Save glue (spec 10 §3.9): `Saves` (the store the app picked, and how its writes went), spec 11 §3.3's triggers asking through `SaveAsked`, `autosave` in `Last`, `open` (a corrupt autosave falls back to its backup), and `entry`, the state a game opens into |
| `saves::store` | Spec 11 §3.2's `SaveSlot`, `SaveStore` and `SlotInfo`; `write_auto` (Auto to AutoBackup first); `NativeSaveStore` (temp file and rename) and `MemorySaveStore`. Nothing else touches storage (`[PRES-070]`) |
| `creation` | `HeroCreation`: the pickers, the name, the dials, the preview, the starter trait's slate |
| `creation::form` | `Form`: the picks as plain data, offering only what content allows (`[PRES-053]`). No Bevy |
| `hall` | The Guild Hall: a "Roster" window (rows of three `slot_frame` pictures, the race portrait, the class crest and the spec icon (`model::spec_icon`), then the name in rarity colour, the only text; a `TalentDot` on the spec icon while a talent waits; the hero line, traits and the waiting talent on hover; a `gold_edge` marked `PartyEdge` shows party membership; each row lies on solid black (`theme::PLATE_FILL`, as the party plates); a click on a row, `HallButton::Hero`, puts the hero in the first empty place of their role (`model::PLACES`: Tank, Healer, three Damage; the party starts empty) or takes them out (a row has no selected state, issue #23); with their role full the click moves nothing, and the row's `RosterTip` hover says which place to free; a dismissable hero's row ends with a small `cancel_box_sized` (`theme::ROW_CANCEL`), `HallButton::Dismiss`, which asks first), the "Party" window (a `PartyStage` filling it, a `SeeThrough` hole, holding the five places as `StarPlace` containers in a star, tank on top, healer lower left (`stage::STAR`, issue #21 round 2): each the client's tooltip border as a `round_rim` around an open `StarOpening` (issue #23), where the place's guild hero stands as a model sized by its own height (`ModelRenderer::height`, `stage::MODEL_HEIGHT` until it is known; `[PRES-122]`, see `hall::stage`) and an empty place shows its role's icon (`model::role_icon`, faded by a `PortraitTint`) on a translucent `EmptyBacking` (`theme::EMPTY_PLACE_FILL`), hidden while a hero stands there, over a rounded `SlotPlate` name plate on solid black (`theme::PLATE_FILL`, issue #21 round 3): the spec's icon (the role's icon for a random) and the name, the spec's line or the role's word in its hover; the places are `stage::CONTAINER` (0.32) of the stage's smaller side; a plate's click takes its hero out), the Dungeons window after the client's group finder (`spawn_dungeons`, `[PRES-121]`: the picked dungeon's art as a banner cropped by `crop_to_fill` (a `CropToFill` marker), a row per dungeon with its radio `DungeonTick`, range in quest colours against the party's level, best clear and locks, a `divider()`, the "No modifier" `cancel_box` and the modifier icons with their tooltips, the big Start); dismiss asks first. A pick updates the screen in place (`sync_picks`, `[PRES-120]`); a snapshot change rebuilds it. While recruits wait, a note under Start says how many (Start is not blocked, issue #65) and a button opens the Recruits tab. A hero away on a mission (`HeroView.busy`, `[PRES-135]`): the row is `Disabled` and a `BusyRow` with no dismiss icon, and its hover adds `missions::busy_line` "(game time)", refreshed each game minute by `sync_picks`. `hero_row` dims a busy hero's name and adds a `BusyTag` "Busy" in every roster list (hall, Heroes tab, Missions Send). |
| `hall::stage` | The party stage (`[PRES-122]`): `place_star` sizes and places the five containers from `star_layout` (`STAR` points, `CONTAINER` share of the stage's smaller side). `PartyModels` holds a model per filled place, spawned from `HeroView.look` through `ActiveRenderer` as hero creation's preview is, playing Stand and drawn over the world (`set_in_front`, issue #21 round 3: no map ground, wall, fog or portal hides them; a run's models never are), each placed by `place_pose` (which takes a fallback rectangle, the place's `star_fallback`, for a screen not yet laid out, so the hero sheet uses it too) in its frame's opening in front of the camera (feet `FEET_LIFT` above the opening's bottom, the model's own height (`MODEL_HEIGHT` until the renderer says) up to 3 % under its top, facing the camera) and re-placed with `set_pose` when a frame or the camera moves; `stand_party` respawns only a place whose hero or look changed, despawns all on another tab, and sets the camera on every hub tab whenever it differs, an empty party too, one record for all so they never fight; `OnExit(Hub)` despawns all. With a dungeon picked that has a `hall_view`, `place_interior` sets the camera to `view_camera(view)` (content's milli-yards as the port's yards) and then loads the view's map (a continent, `InteriorRef { map_id, wmo }`), so the stage looks at the dungeon's portal from outside with the party floating in front; it stays loaded on every hub tab, behind the paper doll's hero on Heroes (issue #27 D1 (a)) and behind the windows of the Guild bank, Recruits, History and Settings (issue #30 D4 (b)) (with no pick, the dungeon `Picks::settle` would take, the hall's picks untouched), and is unloaded on another pick or leaving the hub; the camera stays the view's through loading, ready or failed (`[PRES-013]`). With no view it is `home_camera()`, looking at `HOME` (issue #21 round 2) |
| `hall::model` | `Picks` (dungeon, party, modifier) kept to what the snapshot allows, Start's `StartRun` and what blocks it, and every line in words. Locks are the sim's (`ProgressView.dungeons`, `modifier_list`, `[PROG-060]`, `[PROG-061]`), shown, never hidden. No Bevy. A slot plate's content (`plate`: a guild member, or a random with `RANDOM_PORTRAIT` and its place's `role_icon`, issue #23), a hero's race portrait (`race_portrait`), and the Dungeons window's words: `dungeon_detail` (art and boss names from content), `difficulty` and `party_level` (the quest colours), `clear_line`, `level_range`, `modifier_tip` `Picks::toggle` takes no busy hero in, and `start_problem` refuses a party holding one ("<Name> is on a mission.", `[GUILD-041]`); the place is kept. |
| `hub` | The hub's frame (issue #19, `[PRES-119]`): one `window`, the guild's faction crest and name on it; an `edit_button` "Rename" (asks first) beside the name in the banner's `WindowTitleTail`, the guild level as a round `HubLevelBadge` on the `WindowCrest`, the gold as `coins` in `HubGold` at the tab row's right end (issue #21); Log out (`HubButton::LogOut`, an `icon_button_sized` of `LOG_OUT_ICON`, issue #23) in the window's top-right corner, spawned once; a header row with the rename field while renaming, `Display::None` otherwise; all refreshed from the snapshot apart from the body, the marks kept in place so a focus on the edit icon holds; the roster's size is the Guild Hall's Roster window title; the tab's screen in the body, and `bottom_tabs` (`1–7`, `Tab`) hanging from its bottom edge. `HubTab`, `HubButton`, `GuildNameField`, and `SheetHero` for whose sheet |
| `bank` | The Guild bank tab as the client's bank (issue #29, `[PRES-126]`): since issue #33 only what an old save left in the bank itself (`model::in_bank`: items with no `holder`; nothing new enters but the ability books of issue #68). three `opaque_window`s as the Heroes tab's. "Heroes": an "Everyone" row, then the roster in the Guild Hall's rows (`hall::hero_row`), the picked one in a shown `gold_edge`; the pick decides whose upgrades are arrowed and sorted first (`BankButton::Hero`). "Guild bank": a strip of filter icons (a stock gear icon per `SlotGroup` the bank holds, `SlotGroup::icon`, issue #30, then a crest per class; a second press clears, a hidden `IconLabel` names each for scripts; at its end a Reset panel button, `BankButton::ResetFilters`, clears the slot and class filters through `Filters::reset`, `Disabled` while `Filters::narrows` is false), the crowded warning over `bank_warn_count`, a `bank_frame` grid of `sheet::bank_cell`s as many columns as fit at `theme::ITEM_SLOT`, widened to share the window's width (`bank_columns`, sized in place through `ItemSlotSide`), empty sockets to fill the last row and down to the window's foot in whole rows, four at the least (`bank_rows`, measured by `size_grid`; a new column or row count rebuilds), and the gold in `coins` with the item count at the foot. A cell press picks the item (`BankButton::Item`, again unpicks). "Item": the picked item's icon, name and tooltip lines inline (`ui::tip_text`); *Equip on* as a portrait per hero the sim lets wear it (`BankButton::EquipOn`, the upgrade arrow where it is one); Sell and Destroy as the loot window's gold coin and red cross (`roll_button_captioned`); at its foot *Sell all*: a gear icon (`SALE_ICON`) per quality Poor to Epic edged in its colour (`ui::tinted_item_slot`), the count it would sell in its corner (`SaleCount`), off and greyed when none, the tooltip naming the value and the upgrades, then the client `check_box` *Keep upgrades*. Every sale and destruction asks first and sends one `SellItem` / `DestroyItem` per item. The world behind the windows is the Guild Hall's view, kept loaded by `hall::stage::stand_party` on every hub tab (issue #30 D4 (b)) |
| `bank::model` | The bank's filters, order and grid with no Bevy: `SlotGroup` (the 15 paper-doll slots, weapon kinds folded under their hand, each with a stock gear `icon`), `Filters` (slot group, class, hero, picked item, *Keep upgrades*; `narrows` and `reset` for the slot and class filters), `shown` (the picked hero's upgrades first, biggest first, then slot, quality, item level, name), `bank_columns` (the side widened to the whole width), `bank_rows` (whole rows to the window's foot) and `bank_fill`, `equippers` (the sim's `contributions`, roster order, with the gain), the *Sell all* counts (never an ability book, issue #68). "Unknown item" for a quarantined one (spec 11 §3.6); the class filter reads content's proficiencies as display data and decides nothing |
| `candidates` | The Recruits tab (module `candidates`): the queue as cards, oldest first, with the run each came from. Every card carries Accept (one per hero to dismiss when full: not the created hero, not one on a mission) and Reject, `ChoiceAnswer::Candidate` buttons that send `AnswerCandidate` in any order (issue #65, `[GUILD-054]`); no choice is pending for them, and runs and missions go on meanwhile |
| `missions` | The Missions tab (issue #61, `[PRES-134]`): Board (the mission board's offers, an offer no idle hero meets dimmed with why, the time to the next redraw), Send (the picked offer's description and rewards, the roster as the hall's rows to toggle, busy and under-level rows disabled with the reason, the odds from `Session::mission_odds`, Send and why it is refused) and Active (a card per mission with faces, a progress bar and the game-time minutes left, which follow `Session::now` every frame, and Recall behind a confirm; a ready mission, `is_ready` from `Session::now`, comes first with a gold `BarKind::Ready` bar, "Ready!" and `MissionButton::Collect`, which sends `CollectMission` with no confirm, issue #62). `scripts/missions.json` opens it and sends one Busy heroes elsewhere (`[PRES-135]`): `busy_line` ("On a mission: <name>, N min left" from `Session::now` and the mission's `ends`), `BusyText` (a line kept to the game clock by `show_busy`, the hero sheet's), and `toast_ready`, one toast per mission the first frame it is ready, in any state with a game (`ready_line`, "<Mission> is done: collect it on the Missions tab"); a ready mission's busy line is `READY_BUSY_LINE` (issue #62). |
| `mission_rewards` | The mission reward pop-up (issue #62, `[PRES-137]`): `queue_rewards` turns each released `MissionFinished` (a Collect) into a `RewardScreen` (`reward_screen`, pure: the outcome title, the mission's name and icon, `RewardTile`s for gold, XP per hero, each bank item with the bank's `item_tooltip`, and the recruit, edged in its rarity's colour (`theme::rarity_quality`) with its spec icon under the portrait and a rarity-coloured hover, `TipTone::Tinted`) on the `RewardQueue`; the front one shows over the hub as a `Modal` (`RewardPopup`, `Esc` closes), its tiles (`RewardTileNode`, `RewardTilePicture` with the `Tooltip`) popping in one after another (`tile_scale`) over a glow drawn at startup (`glow_pixels`, `RewardGlowImage`). A press before every tile is in shows them all; then `RewardCollect` closes it and the next screen opens. |
| `history` | The History tab: `GuildView.totals`, then each `RunRecordView`, newest first. Read only |
| `settings` | The Settings tab, and the same screen as a panel over the main menu: auto-pick, speed, skip combat, the offline cap (no auto-equip row since issue #33; the setting stays in the save, off) (presets and an hour either way) and plan, each by its command and read back from `Settings`; the policy editor; UI scale in steps over 0.75x–1.5x, the renderer for the next start, unit names on or off (`[PRES-127]`), the diagnostics panel. The UI scale, renderer and unit-names rows are the app's, kept in the preference record beside the slots (below), not in a save; the menu shows the game rows only for a game in memory |
| `settings::model` | The policy editor with no Bevy (`[PRES-052]`): a kind's rules (the player's, or content's default), an `Edit` giving back the whole `Policy` for `SetPolicy`, the preferences content's `Preference::fits` allows, and the display table, `rule_label`, an exhaustive match over each predicate field and preference |
| `sheet` | The hero sheet, the Heroes tab, as the client's character frame and bank (issue #26, `[PRES-125]`): three `opaque_window`s (issue #27). "Heroes" lists the roster in the Guild Hall's rows (`hall::hero_row`), the shown hero's marked by a shown `gold_edge` (`SheetButton::Hero`). The hero's window has the client's Character, Talents and Spellbook tabs under it (`SheetPage`). Character is the paper doll: an `item_slot` per slot (`model::LEFT`, `RIGHT`, `BOTTOM`) round `SheetModelHole`, a `SeeThrough` space where `sheet::stage` stands the hero's model, the slots sized from the room (`size_doll`), a slot the hero's own inventory holds an upgrade for marked by a `SlotUpgradeDot` (`ui::gold_dot`, issue #27); beside it the name, the hero line, `StatBlock`, traits and lifetime stats; a stat above the hero's base (`HeroView.stat_steps.base`) is drawn `theme::UPSIDE`, its Base, Gear and Talents parts on hover (`model::StatRow`, issue #60, `[PRES-136]`). A press on a slot picks it (`SheetSlot`, again unpicks); the Inventory window's header then names it and what is worn there, with Unequip, and for a worn item its rank bar (`sheet::rank_up::MergeBar`, sliding from the last fill shown) and, with copies in the bags, *Merge N copies* (`SheetButton::Merge`, `MergeItem` with no confirm, off outside its phases, `model::merge_open`); such a slot wears a purple `SlotMergeDot` (issue #71, `[PRES-143]`). A merge that crosses a rank is celebrated by `sheet::rank_up` (`Celebration`, fed from dispatch's released `ItemRanked` by `take_rank_ups`, timed on real time; `draw_rank_up` pops the slot with `ui::pop_curve`, bursts a `RankUpRing` and raises `RankUpWords` "+N" / "Rank up!" over the doll). Talents holds the tiers with a button per option of a waiting one (`PickTalent`). Spellbook (issue #68, `[PRES-139]`) holds the hero's `ability_max` slots in learn order (`model::spell_slots`): a learned ability as a `ui::ability_slot` edged in its quality's colour (`SheetButton::Ability`, `ability_tooltip` with the quality), its name and quality; a slot not learned yet says "Learned at level N". Below, the guild bank's ability books (`model::bank_books`, `book_count`) as `bank_cell`s; with one there each learned ability gets *Apply book* (`SheetButton::ApplyBook`), off on an Epic one (`model::next_quality`) and outside `ApplyBook`'s phases, which asks first naming the ability and its next quality, then sends `ApplyBook` with the bank's first book. The list is `KeepScroll` `sheet.spellbook`. "Inventory" (issue #33, was "From the bank") is a `bank_frame` grid of `bank_slot`s, seven across, the cells touching on the bag's sockets as one frame (issue #27), sized from the window (`size_bank`), the last row filled with empty sockets, a stack showing "×N" (`model::stack_label`; a ranked worn slot shows "+N", `model::rank_badge`, issue #71): every item the hero holds (`model::held`, `ItemView.holder`), what they can wear first, upgrades first with the upgrade arrow, then by slot, quality, item level and name (issue #27), what they cannot wear yet after, dimmed (`CannotWearYet`, `SheetButton::Held`); narrowed to the picked slot by `idle_sim::slot_fits`; a press equips (`Equip`, the sim picks the slot), a right-click (`ui::SecondaryPressed`) sells one item after a confirm (`bank::sell_one_ask`). At its foot the purse and the hero's item count, `bank::sale_square` per quality on the hero's items only, *Keep upgrades* (`SheetKeepUpgrades`; it keeps copies of worn items too, `ItemView.copy_of_worn`, issue #71 D5) and *Sell all on all heroes* (`model::sale_on_all_heroes`); each asks first (`bank::sell_all_ask`) and sends one `SellItem` per item. A tooltip on each, an inventory icon's with what is worn beside it (`TipCompare`). The cell is `bank_cell`, shared with the Guild bank tab (issue #29) A busy hero's window opens with a `missions::BusyText` line (`[PRES-135]`). |
| `sheet::model` | The sheet's rows with no Bevy: the paper doll's slot columns and empty-slot pictures, `doll_side` and `bank_side` (the slots' and the bank cells' sides from the room), `wearable` (who can wear a bank item is the sim's `ItemView.contributions`, narrowed by `idle_sim::slot_fits` to a picked slot, sorted upgrades first, then by slot, quality, item level, name), `upgrade_slots` (the paper-doll slots a bank upgrade goes into), `upgrade_mark`; a tier's options are content's for the spec (ADR-0047) |
| `sheet::stage` | The hero's model in the paper doll (issue #26, `[PRES-125]`, `[PRES-122]`): `SheetModel` holds the shown hero's model on the Character page, spawned from `HeroView.look`, playing Stand and drawn alone in the renderer's studio (`set_studio`, issue #28), placed by `hall::stage::place_pose` in `SheetModelHole`'s rectangle in front of the fixed `hall::stage::studio_camera()` (`stage::fallback()` before the hole is laid out), by its own height once the renderer says. The world camera behind it stays the hall stage's, the picked dungeon's view, which the hall keeps loaded on this tab (issue #27 D1 (a)); it cannot move, turn or relight the hero. `stand_model` respawns the model only when the hero or their look changes (an equip does), re-places it when the hole or its height changes, and despawns it on Talents, another tab and `OnExit(Hub)` |
| `tooltips` | Spec 10 §3.8's builders, `item_tooltip` (*Binds when picked up* under every item's name, issue #33; an ability book, `ItemView.ability_book`, says what it does and to use it from the Spellbook instead, issue #68; a ranked item is named "NAME +N" with a "Rank N" line, a worn item says how many copies wait in its bags, and while ranks are on the last line is the rank progress bar, issue #71, `[PRES-142]`), `aura_tooltip`, `ability_tooltip` (with a learned ability's quality: the name in its colour, a quality line with its power, damage and healing amounts × `quality_power_bp`, issue #68), and a trait's and a talent's, from views and content's display data to `TipLine`s (`[PRES-063]`). No Bevy beyond a colour. `resource_amount` shows Rage and Energy out of 100 as the client does, though the sim keeps them out of `rage_max` and `energy_max` (1000 each). `boon_tooltip` for a boon card. `item_icon` is the icon an item's tooltip shows (none when quarantined). `worn_tooltip` is a *Currently equipped: NAME* comparison panel (`TipPanel`) for what a hero wears in a slot, its first ending in whether the held item is an upgrade (issue #11, `[PRES-115]`) |
| `ui` | The toolkit (`[PRES-060]`–`[PRES-062]`): `theme`, the fonts, `Panel`, `Button`, `IconButton` (`icon_button_sized` for a square one with a hidden label, issue #23), `roll_button` (Need, Greed, Pass), the hub's `window`, `check_box`, `selectable_row` (and its bare `selectable_row_frame`) and `big_button` (issue #19), `cancel_box` (issue #20; `cancel_box_sized` for another side, issue #23), `gold_edge`, `gold_dot` (the roster's talent dot and the paper doll's upgrade dot, issue #27), `slot_frame` and `edit_button` (issue #21), `Tabs` (and the HUD's `flat_tabs`), `List`, `Grid`, `Bar` (and the HUD's `smooth_bar`, `hud_frame`, `hud_text`, and the Native HUD's `client_bar`, issue #36), `Card`, `Modal`, `Toast`, `Tooltip` (and `TipIcon`, `TipCompare`; a `TipTone::Progress` line is a caption over a thin purple bar, drawn by `spawn_tip_line` in the panel and the bank's inline Item window, issue #71), `item_slot` (an item's icon in the client's slot, an empty-slot picture, hover and picked highlights and the drawn upgrade arrow, resized in place through `ItemSlotSide`, issue #26; an `ItemSlotQuality` edge in the item's quality colour on Uncommon, Rare and Epic items, `theme::quality_edged`, issue #27; `tinted_item_slot` for a stand-in gear icon drawn in a `PortraitTint`, issue #30; `bank_slot` stands one on a `BankSocket`, `UI-Bag-4x4`'s socket cut as a tile or flat a dark plate with a thin edge, in a `bank_frame` grid whose cells touch, issue #27; `ability_slot` is a learned ability's icon edged in its quality's colour whatever the quality, Common's white too, issue #68), `Portrait` (and `PortraitTint` to draw it faded, issue #23), `TextField`, and the gallery page |
| `transfer` | Export, import and the manual slots (spec 11 §3.3, §3.4, §3.8): Settings' Saves rows and the menu's slot cards, below |
| `script` | Steps that drive the app as a player would. Built-in ones are in `scripts/` |
| `check` | `--check SECS`, the fault gate for a run on a real renderer (spec 12 §3.9), below |
| `perf` | Where a frame's CPU time goes, for `--check` (`[PRES-100]`) |
| `shots` | `--shot DIR --shot-every SECS`: the window saved every so often |
| `arenas` | `--arenas DUNGEON`: a tour of a dungeon's arenas instead of a game, below |

## The toolkit

A widget is a bundle a screen spawns, with its own marker added: `parent.spawn((button(&fonts, "Start"),
StartRun))`. It says what happened through a `UiEvent` message, and the screen issues any `Command`
(spec 10 §3.8). `src/ui/` cannot name the sim, and it runs with none (`tests/app/ui_fence.rs`, `tests/app/toolkit.rs`).

- **The look** is all in `ui/theme.rs` (`[PRES-060]`). `tests/app/ui_fence.rs` refuses a colour, a pixel size,
  a font size or a bare `Text::new` anywhere else, examples included.
- **Fonts:** Alegreya (OFL, `assets/fonts/`) is built into the binary. On wenilla the client's Friz
  Quadrata takes over when it has loaded, already-spawned text included. The stub keeps Alegreya, as it
  reads no client.
- **Frame textures** (task 5.4.5, `ui/skin.rs`): a frame carries a `Skin` (`Dialog` on panels, modals and
  the summary, offline and choice dialogs; `Tooltip` on cards (before issue #6 the HUD's unit frames and the
  ticker too); `Tip` on the hover window, the same border filled opaque (`theme::SKIN_TIP_FILL`, issue #9); `Button` on labelled buttons and tabs; `StatusBar` on a bar's fill). On wenilla `install_renderer`
  puts in a `UiSkin`, which asks `idle_render_wenilla::client_image` for the client's eight files
  (`UI-DialogBox-Border`, `UI-Tooltip-Border`, `UI-Panel-Button-Up`/`Down`/`Disabled`, the character sheet's
  two tabs, `UI-StatusBar`). As each arrives every frame wearing it is dressed: its flat colours go and a
  nine-sliced `ImageNode` comes, which sizes nothing, so the layout is the flat one's (`tests/app/skin.rs`). A
  border strip is composed into a nine-slice the frame it arrives, as the engine's sprites lose their pixels
  on upload. The stub, and any file that fails, keep the flat theme. Icon buttons, toasts and text fields
  stay flat.
- **Roll buttons** (issue #12, `ui/roll_button.rs`): `roll_button(fonts, RollFace)` is a square picture with
  its caption under it. The picture wears `Skin::Roll`, the client's `UI-GroupLoot-{Dice,Coin,Pass}` up face,
  down while pressed or picked (`UiButton::selected`), greyed (`theme::SKIN_FACE_DISABLED`) when disabled,
  with the `-Highlight` file over it under the pointer (`style_roll_buttons`). Flat, it is a square in the
  button colours with a `theme::ROLL_PICKED` edge when picked. The skin asks for the nine files too.
- **The hub's WoW pieces** (issue #19, `ui/pieces.rs`): `window(fonts, title, crest)` is the client's dialog
  (`Skin::WindowBackground` fill, a `Skin::Window` edge on an overlay over it, the `Skin::WindowHeader` banner
  with a `WindowTitle` and a `WindowTitleTail` after it for a screen's button, an optional `Skin::Art` crest marked
  `WindowCrest` for a badge); `opaque_window` (issue #27) is the same marked `OpaqueFill`, its client fill on a
  solid `theme::WINDOW_SOLID` backing instead of nothing, a `SeeThrough` hole still open; `check_box(checked)` (`UI-CheckBox-*`, checked while
  its `UiButton::selected` is set, which the screen flips); `selectable_row(fonts, label, portrait)` (the
  client's list highlight on the picked row, fainter under the pointer); `big_button(fonts, label)`
  (`Glues-BigButton-*`, its glow pulsing while enabled). Each draws its own face (`OwnFace`), flat on the stub.
  `cancel_box(fonts, label)` (issue #20) is a red "none of these" square the size of an icon button: the
  group-loot Pass picture on the client, a red square with a gold X flat, a gold edge while picked; its label is a
  hidden `CancelLabel` text, so scripts press it by name.
  Issue #21 adds `gold_edge()` (an overlay shown while its `GoldEdge` is set: the client's gold dialog border,
  flat a gold line), `slot_frame(source, size)` (a picture inset in `UI-Quickslot2`, the picture a
  `SlotPicture` child) and `edit_button(fonts, label)` (the guild roster's note button; flat an "E"; its label a
  hidden `EditLabel` text), and `divider()` wears `UI-DialogBox-Divider`. Each flat look is a `FlatLook` child
  that goes once its parent is dressed.
  The window's banner grows with its title (issue #20). The big button's `BigGlow` and `BigHighlight` are the
  client's whole files on `Outset` layers that reach past the button, so their face lines up with it (the
  layout's overflow check leaves `Outset` out); flat, the pulse is `FlatGlow` over the button. The client's
  additive highlights and glow (`Part::additive`) are composed when they arrive (`compose_additive`): their
  brightness becomes their alpha, as Bevy UI cannot add.
  The skin asks for their fifteen files and the panel button's highlight. `coins(fonts, amounts, size)` is a
  sum as counts and `CoinIcon`s (`Skin::Coin`, a quarter of `UI-MoneyIcons` each; flat, the coin's letter in
  its metal's colour, in the same room); `bottom_tabs` is `tabs` for under a window, its `BottomTab`s wearing
  the character-frame tab unflipped, the selected one raised.
  `SeeThrough` marks a node the world shows through (`[PRES-122]`): `cut_see_through` clears its window's own
  fill and draws it as four `WindowFill` pieces around the node, and puts the window's fill back when no such
  node is shown (`see_through_hole` gives the hole in the window's pixels).
- **Client art by path** (issue #19, `ui/art.rs`): `PortraitSource::Art(path)` shows a client texture content
  names (a race's portrait, a dungeon's loading screen) through `ArtImages`, which wenilla's
  `install_renderer` puts in. Each path is asked for once, on first use; on the stub there is no `ArtImages`
  and the portrait stays a flat slot (`[ARCH-031]`).
- **The press feel** (issue #19, `[PRES-120]`, `ui/button.rs`): a button held by the mouse or `Enter` shows its
  pressed face and pushes its text `theme::PRESS_OFFSET` right and down the frame the press lands; an
  activation spawns a `PressFlash` that fades over `theme::PRESS_FLASH_SECS`; a dressed panel button under the
  pointer shows `UI-Panel-Button-Highlight` (`HoverHighlight`). The HUD's flat tabs and text fields keep their
  own look.
- **The HUD style** (issue #6, `[PRES-047]`): the run's HUD wears no client texture and looks the same on
  every renderer. `ui::hud_frame` is a flat `theme::HUD_GROUND` with a 1 px `HUD_EDGE` border and no
  `Skin`; `ui::hud_text` is outlined, unwrapped text; `ui::smooth_bar` is a flat solid fill (the HUD passes
  `theme::hud_fill`, its colour a shade deeper) over a backdrop of its own colour dimmed (`theme::hud_backdrop`),
  which `bar::follow_backdrops` keeps in step when `tint_fill` recolours the fill.
- **The theme** (issue #36, `[PRES-128]`, `ui/look.rs`): Settings → Display → *Theme* picks Native or Flat
  (`Prefs::theme`, default Native). `ui::ActiveTheme` is what is drawn: `ui::pick_theme` sets it each frame
  to the preference where there is a client (`UiSkin`), and to Flat on the stub, changing it only on a
  real change. The HUD style above is the Flat theme's; the Native HUD (issue #36) wears the client's unit frames (`hud/native.rs`): `spawn_party_frame` (`UI-PartyFrame`, the race portrait, `cur / max` bars, no level or XP strip; left of it, outside the art, the hero's spec icon square in a thin black edge with "<Spec> <Class>" on hover, `native::NativeSpecIcon`, `theme::NATIVE_PARTY_SPEC_ICON` and `NATIVE_PARTY_SPEC_GAP`, which widen the Native `party_width`, issue #41), `spawn_enemy_frame` (the client's half-black frame background, the name on the band tinted hostile red, `cur / max` bars and the level in a box joined to the band's right end, `native::NativeLevel`; a thin black edge around the backing and the level box, `native::NativeEdge`, issue #36 round 5; no target art or portrait since issue #36 round 4, `kind_portrait` kept on the asset list unused), the client's cast bar with its spark (`spawn_cast`), under enemy frames only (a Native party frame has no cast bar, issue #36 round 3), and aura icons with the time under them (`spawn_aura`). `UnitFrame` carries a creature's `classification` and `kind` from its def. A theme change remakes the frames on the next frame. Each side's frames share one scale fitted to its column (`hud/metrics.rs`): the party's from the party's size and the window (`HudMetrics::party_frame`, `party_column_height`), the enemies' from the pack's size and the window (`HudMetrics::enemy_frame`, `enemy_column_height`), never below `theme::NATIVE_SCALE_MIN`; text keeps its size, the bar words aside (`native::bar_text_size`, no less than `NATIVE_BAR_TEXT_MIN`). A resize, a new UI scale, a new party size or a new pack remakes them. Measured at 1280×720 × 1.5: party 0.62, a four-enemy pack 1.0 (six 0.82).
- **Native outside the HUD** (issue #37, `[PRES-129]`, `ui/look.rs`): Flat stays as it was, and Native adds
  things that Flat takes off again, live both ways. A `NativeSkin(skin)` frame wears that skin only in Native
  (`apply_native_skins`, which keeps its flat colours in `FlatColours` and puts them back); a `NativeSwap` frame
  trades one skin for another (a panel's close button: a client button in Flat, `Skin::Close`,
  `UI-Panel-MinimizeButton-*`, in Native, its "X" hidden by `containers::hide_close_labels` and lit by its own
  highlight); a `NativeClear` frame drops its flat fill (a panel's title strip, clear on the dialog); every text
  without a shadow of its own gets the client's (`MasterFont`'s, `theme::client_text_shadow`) with a
  `NativeShadow` marker (`apply_text_shadow`). Native-only dressing: text fields (`Common-Input-Border` as
  `InputBoxTemplate` cuts it), toasts and the export box (the tooltip frame), a plain bar's track (`UI-StatusBar`
  in `theme::BAR_TRACK`), the hub's level badge (`MiniMap-TrackingBorder`'s ring on a solid ground) and the
  hall's dungeon banner (the gold border over the art). The run panel is the client's chat frame in Native
  (`player::ticker::spawn_chat_panel`: `ChatFrameBackground`, `containers::chat_tabs`, the meter's bars on
  `UI-StatusBar`), rebuilt when its `PanelLook` differs from `ActiveTheme`; the boss loot pop-up is a strip per item
  in the client's group loot frame (`loot_rolls/native.rs`, chosen when it opens): each `NativeLootItem` column
  holds the stock 243 × 84 frame (icon, name, Need · Greed · Pass with the client's one-word button tooltips)
  and our extras below it; only the icon carries the item tooltip; a press locks the item and hides its column
  in place (issue #39). The stub is always Flat.
- **Portraits** ask the port for an `ImageHandle`, and `PortImages` is the seam from each renderer's
  registry to a Bevy image, which is the only code that knows both registries. `PortImage.crop` is applied there.
- **Keyboard** (`[PRES-062]`): the arrows move the focus and `Enter` presses. The focused button wears
  a gold ring only while the keyboard put the focus there (`FocusFromKeys`, as tooltips do): a click
  focuses a button without one (issue #30). `Tab` and `1–7` belong to
  a `Tabs` row with `hotkeys`, except that inside a modal `Tab` moves the focus, which stays trapped, and a
  focused `TextField` takes them as text. `Esc`
  answers the top modal `false`. A screen's root needs a `TabGroup` for its buttons to be reachable.
- **`TextField`**, as Bevy 0.18 has no text input: focused like a button, it takes the characters typed
  (`KeyboardInput`'s text) up to its `max_chars`, and `Backspace`; a bar shows while it has the focus. It
  says `UiEvent::Edited`, and the screen reads its `TextValue`. No caret movement, selection or paste.
- **`UiButton::picked()`** marks a button as the current pick, as a selected tab is.
- **`Tooltip(lines)`** on any node shows its `TipLine`s beside it while it is hovered, or has the focus from the keyboard (`FocusFromKeys`: a click focuses without it, issue #20), one
  at a time, to the left where the window has no room and growing up in its lower half. It is placed after
  layout, so it lands a frame after the anchor does. The lines come from `crate::tooltips`. A `TipIcon` beside
  it puts that icon in the panel's top-left corner, the lines in a column to its right (item tooltips, issue #9).
  A `TipCompare(Vec<TipPanel>)` adds comparison panels beside the main one, as the client's Currently
  Equipped tooltips (issue #11, `[PRES-115]`): columns of two on the main panel's far side, then on the
  anchor's other side, kept inside the window; what finds no room is counted in a dim "+N more not shown"
  line on the main panel. Each panel is a `TooltipPanel { anchor, compare: true }` in a `TooltipColumn`.
- **`scroll_body()`** is a `panel_body` that scrolls, by the wheel too, when what it holds outgrows its room.
- **`KeepScroll(ScrollKey)`** (issue #67) on a scroll body keeps its `ScrollPosition` across a despawn and a
  respawn with the same key: observers save it into the `ScrollMemory` resource on `Remove` and put it back
  on `Add` (no per-frame work). `ScrollKey { list, of }` names the list, `of` a hero id for a per-hero list
  (`ScrollKey::one` when there is one). Layout clamps the position to the content each frame without writing
  it back, so the restore needs no wait for the rows. `ScrollMemory::forget` sends every list to the top.
  Every hub scroll list carries one (`[PRES-138]`); `hub::forget_scroll` clears the memory on entering the hub.
- **`divider()`** (issue #20) is a flat gold line (`theme::DIVIDER`) the full width of its column, with
  `SPACE_S` above and below, between two parts of a column (the Dungeons window's list and modifiers).

`just gallery` saves every widget at 1280×720 and 2560×1440 at the slider's two ends, in `target/gallery/`,
with no window. On wenilla it takes `--window --renderer wenilla --data DIR --features renderer-wenilla`.
`tests/app/toolkit.rs` measures the layout in Alegreya, as the client's font is not in the repo. Friz Quadrata
is wider, and has only been checked by eye, on the Windows build at 1280×720 and 1.5×.

## Diagnostics

`F3` opens the panel in any state, and `FatalError` opens it unasked. Every field of spec 10 §3.10 has
a row, and one with nothing to say reads `n/a`, so the block keeps its shape. The save slot is the
autosave and where the store keeps it, and the last autosave how long ago it was written, or why it failed. Open, it rereads four times a second, and takes no snapshot (`[PRES-100]`). Bevy's own
plugins give the frame times and, on native, RSS. A page reports wasm memory, not the JS heap, as
`performance.memory` is Chrome's alone. The commit comes from `build.rs`.

*Copy diagnostics* pipes to `clip`, `pbcopy`, `wl-copy`, `xclip`, `xsel` or `clip.exe`, whichever works,
and uses `navigator.clipboard` in a page, with a toast either way. If none works the toast says why and the
text goes to the log. `clip` takes the console's code page, so a non-ASCII path can come out wrong on Windows.

## Pacing

`player::pacing::Pacer` works in game time, and its clock runs at real time times the speed, so 4× scales
the sim, the ticks and the padding by one multiplier, and a change reaches what is already queued. Lead
stops at `MAX_LEAD` (`[PRES-021]`), and what the sim earns past that is gone rather than owed, so a 12 s
frame costs 20 ticks. A beat's padding is the least time before the next event, and quiet ticks count towards
it, so only overlapping beats fall behind. Lag is the presentation time still owed, until the last queued
beat has played out: that is what catch-up reads, since lead alone cannot pass `MAX_LAG_TICKS`. Above it padding goes to its floor by twice
`MAX_LAG_TICKS`, spreading collapses above that, and above three times it an event comes out marked
`cut_animation`, which the fight reads (below).

Events come out on the clock in `Run::Walk`, `Combat` and `Summary`, at once in the hub and for a script's
`ticks_per_frame`, up to the answer in `Run::Choice`, and not at all in `Run::Loading`. They stop at the
first one that moves a state, for a frame, with the sim waiting too.

`Session::view` is the snapshot for anything that reads each frame: it rebuilds only once events or a
command said something changed (`[PRES-100]`). It is as of the sim, which leads the screen, so the HUD
does not read it: it draws `Frames`, the sim's view of the tick on screen.

### Watch time

Run durations are sim ticks; watching one takes longer, because a beat's padding stretches each fight. Task
5.1.3 measured one seeded run of each dungeon at 1x on simulated 60 fps frames
(`tests/app/pacing.rs`, `watch_time_per_dungeon`, `cargo test -p idle-app --test app pacing -- --nocapture` prints
the table): a fresh party as spec 12's run-duration rows measure it (`fresh_min_level`: the dungeon's lowest
level, starter gear, Horde, auto-pick, through `idle_sim::harness`), seed 1, at `c02279e`'s content. A fight
runs from `CombatStarted` to `CombatEnded` in the sim, and on screen until `CombatEnded`'s `FightEnd` beat
has played; everything else, choices and events included, is the walk.

| Dungeon | Outcome | Fights | Run: ticks / watched | Factor | Walk: ticks / watched | Factor | Fights: ticks / watched | Factor |
|---|---|---|---|---|---|---|---|---|
| RFC | cleared | 18 | 6176 / 1164 s | 1.88x | 2032 / 202 s | 0.99x | 4144 / 962 s | 2.32x |
| WC | cleared | 29 | 13 971 / 2152 s | 1.54x | 7611 / 760 s | 0.99x | 6360 / 1392 s | 2.18x |
| DM | cleared | 17 | 8919 / 1711 s | 1.91x | 2219 / 224 s | 1.00x | 6700 / 1487 s | 2.21x |

The walk plays at the sim's pace; fights take 2.2 to 2.3 times their ticks, so a dungeon's factor is how
much of it is fighting: WC, the most walking, 1.54x, RFC and DM about 1.9x. `BEAT_PADDING` and the
`FightEnd` beat are where it would move, and they stay unless the owner asks. The test's guard is 2.5x, a
factor running away, not a target.

## Dispatch and the ticker

What the pacer lets out is dispatched in `player::release` (`[PRES-020]`): `Router::route` says what moves a
state, and `player::ticker` shows the line. `route`, `describe` and `kind_name` have no wildcard, and
`tests/app/describe.rs` scans their source for one, since `clippy::wildcard_enum_match_arm` was tried and stayed
silent on `route`. `Coverage` counts each variant in from `drain_events` and
out of dispatch, and `{ "expect_dispatched": [...] }` fails a script if any went nowhere.

`player::describe::describe(&EventKind, &Snapshot, &Names)` gives every event one line (`[PRES-042]`).
`Names` adds what the snapshot cannot say: display names from content, and `Cast`, who is in the fight being
shown, since the snapshot leads the screen and unit ids restart each fight. `idle-headless play` keeps its
own text for now (spec 10 §7 Q2).

The ticker is 8 lines bottom left, under the party's frames, on a see-through panel that cuts a long line at its
edge rather than wrapping it, so the middle of the screen is the fight's. A `WalkProgress` replaces the one before it
there, and resource, threat and full-bar lines are left off. `--ticker FILE` writes every line, and `just smoke` leaves `target/smoke-ticker.txt`.

The panel (300 px, a flat `ui::hud_frame` in the HUD style, issue #6, `[PRES-047]`) has two flat text tabs
(`ui::flat_tabs`: the chosen one white and underlined in gold), *Damage* (shown on entering a run) and *Log*, in an
18 px header strip with the fight's clock at its right end, over a body of fixed height
(`theme::TICKER_BODY_HEIGHT`, what the 8 lines took), so switching moves nothing. Which shows is `hud::meter::LogTab`,
kept for the app session; the hidden body stays spawned and up to date, so `TickerText` is always there to read. The
HUD's tabs take no keys (`1–4` are speed and skip). `show_released` feeds `DamageMeter` each released event before the
ticker: a party unit's `amount - overkill`, never to itself, so at `CombatEnded` it equals `UnitTotals.damage`
(`[PRES-045]`). The last fight stays up until the next `CombatStarted`; `RunStarted` and the menu clear it. A run's
preparation fight (`CombatStarted { prepare: true }`) neither resets nor feeds it (`[PRES-118]`). Its five
bars are 18 px `ui::smooth_bar`s re-tinted to the class colour, `1. Name` left and `12.3K (215.4, 45%)` right (total,
DPS over game ticks, share). Nothing under `TickerPanel` carries a `Skin`.

## The walk

`Boot` reads each dungeon's `path.json` into `DungeonPaths`. One that is missing or wrong is on the diagnostics
panel, and that walk stands at the origin (`[PRES-013]`). `Run::Loading` puts up the loader and asks for the
interior, with the sim held (`[PRES-003]`), and leaving it spawns the party from the run's view
(`[PRES-031]`), so a model's failure cannot be taken for the interior's, and a save loaded mid-run will stand
where its view says.

**Where they are** comes only from `WalkProgress` (`[PRES-024]`): a share of a segment is a distance along the
path, and the column goes there over the one tick that event stands for, so frames fall between values the sim
gave. A file with a span for every segment keeps them. Any other shares the path evenly among the segments
(`[PRES-030]`), so speed varies with each segment's `length_ticks`. Since task 4.7.2 all three v1 dungeons
have a span per segment, so the even share is a fallback for a hand-made file.

**The column** is five along the path, 2 yards apart and up to 1.2 to either side (issue #2): the rear starts on the
first waypoint and the leader ends on the last, so nobody leaves the path, and a path too short closes it up.
Models turn at bends at a limited rate. Run plays while progress changes, and Stand once it has not for three
ticks, or at once on `CombatStarted` or `RunFinished` (`[PRES-032]`).

**The camera** is chase (spec 10 §7 Q1), 8 yards behind the middle of the column and 5 up (issue #2's starting
values; `walk::CHASE`), so the rear stays about 6 yards from the lens. It is
handed the whole path once, for the stub's walls, then only the chord it is on, as a whole path's basis points are
half a yard apart on Wailing Caverns. A node holds it for half a second of game time while the party goes on, and
it then closes the gap.

**A boss's node** puts its name up for three seconds, over the fight that starts on the same tick. Until task 4.3.2
the party just stands through a fight.

`just walk-shot` saves the real app on the stub, walking, to `target/gallery/walk.png`.

## The fight

`scene::combat` borrows the party's models from the walk and spawns the enemy's. `CombatStarted` starts a 0.4 s
swirl (`Swirl`, a full-screen `theme::swirl` panel) with the enemy already spawned, out of view. Half way through
it, under cover, everyone goes to their marks and the camera to the wide shot at the client's 44.1°. The marks
are spec 10 §3.6's (issue #2, `[PRES-044]`): the tank alone in front of the enemy front row's middle, melee
beside its ends, the healer behind the tank (issue #2 rev 2), ranged on the arc's sides with a clear line to
it, all facing it; an arena clear less
than 4.5 yards either side (`ArenaOverride::clear_left`) squeezes the party's laterals into it. The places are
the constants at the top of `scene/combat.rs`. The fight
then plays by event:

A run opens on its preparation fight (`CombatStarted { prepare: true }`, spec 06 §3.11, `[PRES-118]`): the
same staging with the party alone where the walk shows it at the path start, the ticker's "The party prepares.",
no roar at its end, and the entrance event's pop-up over the arena until the walk takes the party back. Skip
combat skips it like any fight, toasting "Preparation skipped." (`Control::note_fight`).

| Event | Calls |
|---|---|
| `CastStarted` | The ability's hold (`tables::anim::cast_loop`), looped, if it has one, and `cast_visual(Hold)` on the caster with the event's targets on screen, less the caster, for a beam (tasks 4.8.2, 5.4.4), stopped however the cast ends: `AbilityUsed`, `CastInterrupted`, `UnitDied`, `UnitFled`, `CombatEnded`, the fight's end. Not on a skip, under the swirl, or once the fight has ended. Tagged `cutin`, a cut-in, below |
| `AbilityUsed` | Its one-shot (`one_shot`), by `visual.anim` and the unit's hands. No `anim`, nothing. A proc during somebody's cast does not break it. And `cast_visual(Release)` on the caster with the event's targets as for a hold, which ends itself, then `spawn_spell_visual` from the caster's `HandR` to each target's `Chest` (its own with no target), at 24 yards a second of game time; not on a skip, under the staging swirl, or once the fight has ended. The scene stops each 1.5 s after it lands |
| `AuraApplied`, `AuraRefreshed` | `attach_aura_visual` on the holder, once per aura and holder, a skip included |
| `AuraRemoved`, `AuraExpired` | `stop_fx` on it |
| `Damage` | `COMBAT_WOUND`, unless no HP went, it killed, the target is down, or it is casting. A crit of a quarter of the target's most HP or more, a cut-in |
| `UnitDied` | `DEATH`, which holds |
| `UnitResurrected` | `RISE`, back on the mark and in view if it had run |
| `UnitFled` | `RUN`, a 1.6 s move to 13 yards behind it, then out of view |
| `UnitActivated` | Into view |
| `CombatEnded` | `BATTLE_ROAR` from the standing party on a win (not after a run's preparation, `[PRES-118]`), and a fade to 70% on a wipe, which stays for the summary |

`Beat::FightEnd`'s 1.5 s holds the timeline after `CombatEnded`, so the roar and the last fall show. The next
thing the walk has to say starts another swirl, and under it the enemy goes and `WalkScene::resume` puts the column
back where it stopped, with the chase camera. While a fight has them, the walk keeps its progress and moves
nothing. A hero still down at that point, under `modifier:no_resurrection`, is out of view until the next fight or a
raise, as a body does not run. Every visual the fight still holds, a run aura's or one landing, is stopped as the
fight is let go of, so `fx` in diagnostics is 0 between fights.

`Dispatch::cut_animations` is catch-up's last stage or a skip: no one-shots, no swirl, no flee run, and a raise is
a plain Stand. Death is a pose, so it is kept. So `[PRES-023]` holds model by model, and `tests/app/combat_scene.rs`
checks each unit's clip and visibility against the sim's `status` at every tick of every golden.

**Cut-ins** (§3.6): a `cutin` cast goes over the caster's shoulder for 0.6 s of game time, and a crit of 25% of
its target's most HP pushes the camera a third of the way in on the target for 0.4 s; each blends in over 0.15 s
and back to the wide shot over 0.3 s. One at a time, none under the swirl or after `CombatEnded`, which takes the
camera back. `play_scene` turns them off at 4× and while catch-up is squeezing (`FightScene::allow_cutins`), and a
cut has none. Seven casts carry the tag: Starfire, Aimed Shot, Flamestrike, Chain Heal, and the boss casts Fire
Nova, Naralex's Nightmare and Molten Metal.

A fight stages at `path.json`'s arena for the segment nearest the party, or with none, at the point
the party had reached, facing its way (`[PRES-043]`). An arena `tools/path-author` baked carries its floor's
heights, and every unit stands on them (`ArenaOverride::floor_at`); a hand-placed one stands them at the origin's. `FightScene::load` stands a fight from its view for a save loaded into one.
`just combat-shot` saves the first fight on the stub to `target/gallery/combat.png`.

## The HUD

`hud::model::HudModel::update` turns `Frames::shown()` into a `UnitFrame` per unit in the fight, party and enemies
apart, a reinforcement not yet in it left out. Every number is the view's, so frames need no `CombatStarted` and a
save loaded into a fight draws from its first view (`Pacer::resume_at`, `Session::resume`). A party frame's XP
bar is the view's `xp` over `next` (`hud::model::xp_fraction`), none at the level cap; the ATB is not drawn
(issue #3), and an enemy frame keeps the XP bar's slot empty for its cast bar. Two rules move between ticks,
by `Pacer::into_tick` (`[PRES-040]`, ADR-0034):

- **A cast bar** runs over the ability's `cast_ticks` to `ends_at`: the view keeps no start, and this is the rule
  that draws a loaded save as the game drew it. A hasted cast's bar starts part filled.
- **An aura's sweep** is `until` less the tick over its `duration_ticks`, and stands still from the first tick its
  holder is seen down. Hidden auras have no icon.

Each aura icon carries a `Tooltip`, `hud::aura_tip`: `aura_tooltip` of the aura as its frame has it, with
content's `aura_lines`, time left as of the tick on screen, or as of the tick its holder went down (`AuraFrame.clock`),
so it stands with the sweep (`[PRES-063]`).

**Between fights** (task 5.4.1, D10 of Phase 5) the party keeps its frames: `Frames::walk` holds the sim's
`run.vitals` (`Game::party_vitals`) as of the tick on screen, kept only where it changed, and `walk_frames` turns
each member into a frame with name, level, HP, resource and XP and no cast or aura (`HudFrames.walk`; the
aura area takes no room, so a walk frame is its block alone). They show on the walk, through a choice and a fight's last beats, not while loading or on the
summary. A member carried dead reads Dead.

**The look** (issue #6, design A, `[PRES-047]`): a frame is a row of a 220 px flat `ui::hud_frame` block and,
on the screen's inner side, an aura area six 22 px icons wide. The block holds a 24 px `ui::smooth_bar` in the
class colour (an enemy's hostile red, grey once down) with the level and name at its outer end and
`hud::model::hp_text`'s `4.2K | 87%` at its inner one (enemy frames mirror it), a 6 px resource bar and a party
frame's 2 px XP strip; under it, 2 px apart, the cast bar's 16 px slot, which keeps its room between casts: the
ability's icon, its name and `hud::model::cast_time_text` of `CastFrame.secs_left`. Auras show debuffs first
(red edge) then buffs (black edge), the picture zoomed past its baked border, seconds left at the foot under a
minute (`aura_secs_text`), stacks top right. At most `theme::HUD_AURA_ROWS` (2) rows show: past twelve
auras, `hud::shown_auras` keeps the first eleven and folds the rest into a last `+N` icon (`AuraMore`, not an
`AuraIcon`) whose tooltip names them, debuffs in red. Nothing under a `HudColumn` carries a `Skin`.

An untimed buff that every party unit not down carries at the same stacks (a boon, Power Word: Fortitude, a
blessing) is on no party frame: `hud::model::party_auras` lifts it into `HudFrames.party_auras`, and `hud` draws
it once in the party buff row (`PartyAuraRow`, its icons' `AuraIcon.unit` `None`) under the party frames, a
frame wide, two rows of `theme::HUD_PARTY_AURAS_PER_ROW` (9) with the same `+N` fold. The row sits under its
heading, "Party Buffs" (`PARTY_BUFFS_LABEL`), in a `PartyBuffFrame` column; heading and row show and hide
together, hidden when empty and on the walk (`[PRES-117]`, issue #13). The party side is a root `ZIndex(1)` over the meter/log panel: at 1280×720
× 1.5 the row reaches into the panel's top edge, which the layout test allows for that pair alone.

`hud` draws the frames, remakes them when the fight or its units change, and otherwise moves bars, words and
sweeps in place. Each frame's node holds its `UnitFrame` (`UnitFrameNode`). `tests/app/hud.rs` plays a whole RFC run
and holds every frame drawn, the walk's too, and every aura icon's tooltip, to a separate game fed the same
commands; `hud`'s own test loads 120 saves made
mid-fight and draws each the same. `just hud-shot` saves the first fight at 1280×720 and 2560×1440.

**Floating text** (`hud::floating`, `[PRES-041]`): each `Damage` and `Heal` puts its own `amount` over the
target's `Head`, in the school's colour and larger for a crit, with `absorbed` or `overheal` beside it in words
(`80 (40 absorbed)`, `+300 (120 overheal)`). It rises 56 px and fades over 1.4 s of game time; texts on one unit
take three places to the side by turns. The head is read once, on the frame after the event and before that
frame's events reach the scene (`anchor_floating` runs ahead of `play_scene`), so no read sits beside a
`set_pose`; a target still being staged waits, and one out of view gets none. The point goes to the screen
through the renderer's `scene_point` and the engine's `Camera3d`, so with no window nothing shows. The nodes are a
pool of 24 (`ui::floating_text`), made with the run; a busy fight's newest text takes the oldest's node, which
rewrites its words into the buffer it has (`[PRES-100]`). A skip or catch-up's last stage shows none. The
in-crate test plays a whole RFC run at 2× and checks each frame.
Those are the **game rules** (`FloatRules::Game`). In the Native theme on a renderer that draws combat text
itself (`draws_combat_text`, issue #35) `take_floating` picks the **client rules** instead, the one place
the choice is made (`float_rules`, issue #36 D4); Flat keeps the game rules and the overlay on every
renderer, so Flat on wenilla floats the overlay's text, not the client's. The client rules are the 1.12 client's look, a bare number (a partial absorb
shows only the number), `Absorb` for a whole absorb, `+N` for a heal; white (`CLIENT_WHITE`) when the damage
follows its source's `basic_attack`-tagged `AbilityUsed` in the same tick, else the client's gold
(`CLIENT_GOLD`); red (`CLIENT_RED`) for damage on a hero, green (`CLIENT_HEAL`) for a heal; a crit by its
`FloatStyle`, not its colour. Each such text is handed over once with `float_text` where its head would have
been read (same waits), and leaves the pool; no overlay node shows. A second whole-run test
(`native_floats_by_the_client_rules`) checks that every client text reaches its target's model once, and a
third (`flat_floats_by_the_game_rules`) that Flat on the same renderer hands it none. Wenilla answers `true` and draws them with the client's WORLDTEXTSTRING engine (`idle-render-wenilla`'s
`combat_text/`); the stub answers `false` and keeps the overlay.

**Unit names** (`hud::nameplates`, `[PRES-127]`, issue #34): every unit the walk or combat scene shows has
its name over it. The app decides who has a name and what it says; who draws it depends on the renderer. On
wenilla (`draws_names`) the renderer draws the 1.12 client's overhead names in the world, at the model's
PlayerName attachment, depth-tested and sized in the world (`idle-render-wenilla`'s `names.rs`): `send_names`
hands each model's lines and tone over through `set_name`, only when they change, and the overlay below is
hidden. On the stub (and any renderer that does not draw names) the app's overlay draws them, over each `Head`, hero blue (`theme::NAME_HERO`) or enemy red (`theme::NAME_ENEMY`), a guild hero with a
`<Guild Name>` line under it. The list comes from the scenes (`FightScene::shown_units`, which takes the walk, so
a party model is listed once), never the renderer: none over a downed, fled, held-back or stand-in unit, none
while the swirl stages a fight. The list is taken in `Update` after `play_scene`; heads are read and names placed
in `PostUpdate`, after every `Update` system (a renderer's socket copy included) and before UI layout, so a head
and the camera it is projected through are always from the same frame (issue #34 rev 2: read in `Update`, names
jittered over running units). A pool of 11 nodes
(`NAMEPLATE_POOL`: five heroes and content's largest fight, a test checks it), made with the run; a node rewrites
its words only for a new unit. Settings → Display → *Unit names* off draws none (`Prefs.unit_names`). Off, a renderer that draws names
is sent `None` for each. No renderer draws `spawn`'s `nameplate` argument.

**Ability flash** (`hud::flash`, `[PRES-046]`, issue #5): when a party unit starts a cast (`CastStarted`) or
uses an instant (`AbilityUsed`), its ability's icon (`AbilityDef.icon`, 36 px) shows over the centre of its
body, its `Chest` socket. It holds solid and still for 1.05 s, then fades over 1.35 s while sliding 24 px down
(`theme::FLASH_SLIDE`), all game time; a cast's icon stays solid and still while the cast runs and fades from its
`AbilityUsed` or `CastInterrupted`. No pop (issue #5 round 3). A unit has one at most: its next use replaces it. Enemies show none; basic
attacks do. The chest is read every frame ahead of `play_scene` (`anchor_flash`), so the icon stays on a hero
who moves. The nodes are a pool of 5 (`ui::empty_portrait`, which asks the renderer for nothing until it has a
picture), made with the run; each party unit has its own node for the fight, by its place in the party
(`AbilityFlash::slot_of`), so its icon never moves between nodes (which blinked a cast's icon when a party-mate
acted). A node gets a new icon through `Portrait::set_source` and stays hidden until that
picture is ready. A skip or catch-up's last stage shows none and takes down what is up. The in-crate test plays
a whole RFC run at 2× and checks each frame that every flash is a party unit's latest use and keeps its node.

The bar at the top right has 1x, 2x and 4x, the speed in force picked out, *Skip fight*, and *Abandon*, which asks
first and then sends `AbandonRun` (`[RUN-019]`). The run goes on while it asks.

## Skip, pause and choices

**Skip** (the button, `4`, or `Settings.skip_combat` at each `CombatStarted`) lets events out at once, with
the sim ticking in step when the queue runs out, up to the next `CombatEnded` or `RunFinished` and on to the
end of that tick, as a fight's restore and raises follow its `CombatEnded`. Nothing is dropped: each event goes
through dispatch, one state change a frame, and the lead never passes `MAX_LEAD`. A toast says how it went.
Pressed on the walk it takes the rest of the walk and the next fight, as spec 10 §3.4 says "the next", and a
choice on the way ends it.

`Frames` keeps the sim's `CombatView` for each tick the screen has not reached, so what is shown is
`snapshot().combat` for that tick, by construction, whether skipped or not. `status` on each unit is its pose.
`Pacer::frame_tick` says which tick: a bar must not move before its hit shows, so a tick counts from its first
event, or the clock if it has none. `player::skip`'s tests hold every frame of a whole run to a separate run
of the sim. That is one `CombatView` a sim tick in a fight, 10 to 40 a second, not one a frame (`[PRES-100]`).

**Pause** (`Space`) stops the sim and the timeline in `Run::Walk` and `Run::Combat`, and is no sim state. `1`,
`2` and `3` are the three speeds, through `SetSpeed`. A modal has the keyboard to itself, and none of these mean
anything in `Run::Choice`, `Run::Summary` or `Run::Loading`.

**`Run::Choice`** holds the sim and the player while the rest of the app runs, so a scene must not be scoped to
`RunState::Walk` or `Combat`, or the overlay would end it: `DespawnOnExit(AppState::Run)`. The overlay is a title
of §3.7 (below), with the arrows and `Enter`. `Esc` cannot close it, as the sim waits for an
answer, so it steps aside to show the scene, and `Esc` brings it back. With auto-pick on, the sim gets the
tick that answers (`[SIM-002]`), and nothing is drawn for a choice already answered.

## Choices and the summary

`choice_ui::layout(&Choice, Facts)` says what a choice looks like as plain data, from the choice, the snapshot's
views and content's display strings (`[PRES-050]`), and its `match` on `ChoiceKind` has no wildcard
(`[PRES-051]`). `screen_of` says where each kind goes:

| Kind | Screen | What it shows |
|---|---|---|
| `BoonPick` | overlay | a card per boon (icon, name in its category's colour, the category in words, the sim's `aura_lines`, the downside in red, and a `Tooltip` from `boon_tooltip`) and Skip |
| `EventDecision` | overlay | the event's name and text, a button per option with its risk and cost |
| `Vendor` | overlay | the run's gold, a button per ware with its price; what the sim disabled is greyed and says *Unavailable* (ADR-0044 changes only which) |
| `TalentPick` | summary | *Pick a talent for NAME* and the tier, from the choice's `context`; a card per talent with its description |
| `Invite` | summary | a card per random from `RunView.randoms` (class crest, rarity in colour and words, spec, traits) and Decline; into a full roster, one button per dismissable hero, carrying `ChoicePayload::Dismiss` |
| `StarterTrait` | hero creation | a card per trait (its icon, name, flavour and the aura's `aura_lines`) and *Choose NAME*, in a dialog over the screen. An option names its trait by name, which content keeps unique |
| `LootRoll` | loot pop-up | `loot_rolls.rs` (issue #7, `[PRES-113]`): *BOSS defeated!* and a card per held item from `RunView.loot_rolls` (64 px icon in a quality-coloured ring, name, quality and slot in words, *Upgrade for NAME*, who may roll with randoms dimmed) with Need · Greed · Pass roll buttons (`roll_button`, `LootPick`, issue #12), Pass only where the sim disabled Need and Greed. A press locks that item's answer (`LootPicks::lock`, issue #39 D1 (b)) and hides its card in place (`LootItem` `Visibility::Hidden`, D3 (a)), its buttons `Disabled` and out of the tab walk, the focus on the next item's first enabled button; the last lock confirms the batch; no *Roll!*, no *Pass all*, no picked state, in either look. The script runner presses Need (else Pass) per item (`UiPresses::loot_pick`). The icon, name and buttons (Flat; in Native the icon only) carry the item's tooltip with a *Currently equipped* panel per guild roller and slot from `RollerView.worn` (`TipCompare`, issue #11, `[PRES-115]`); the results' icons carry the item tooltip alone. `LootPicks` keeps a `LootRollChoice` per item and `answer_loot_rolls` answers each `LootRoll` of the batch with them, once per choice, so the pop-up opens once per boss. It scales in (`pop_in`). Then the results (`[PRES-114]`): `collect_results` keeps the confirmed batch's `LootRolled` events as the timeline lets them out and, after the last, opens *The rolls* (`results_model`: per item each roll marked Need or Greed with the answer's small face, the rolls high to low, ticking up in turn, then any Greed a Need left unrolled (*Greed -*), the winner's row popping in the quality colour, a ring burst for a guild win, *Won by NAME!* / *NAME takes it* / *Goes to NAME* (no one rolled; the quiet roll's pick, `LootRolled.assigned`) / *The randoms keep it* (no guild hero to take it; run loot never enters the bank, issue #63); a tap skips to the end) and holds the timeline and the sim (`Control::set_held`) until Continue; each `LootRolled` ends a frame's release so the boon pick cannot slip out first. With auto-pick on no pick pop-up opens: the sim's `LootRollsHeld` starts a watched batch (`LootPicks::watch`), whose results open the same way with a dim *Going on in N s* line and close by themselves `LOOT_AUTO_CLOSE_SECS` (4 s) after the animation (`AutoClose`), or at Continue (issue #15). `layout` still has a plain Need/Greed/Pass rendering |
| `OfflineRecruit` | Recruits | raised and answered by auto-pick in the same tick (issue #65), so never on screen; the Recruits tab answers the queue with `AnswerCandidate` |

A boon slate's `BoonOffered` comes just after its `ChoiceRequested`, where the timeline stops, so `ChoiceNotes`
(the slate's boons, and the event an `EventDecision` or a vendor comes from, each by choice id) follows the
events as the sim sends them, in `Frame::collect`. A save loaded mid-choice has none, and the cards fall back
to the options' labels and categories.

**`Run::Summary`** shows the outcome, where a wipe happened and what ADR-0004 keeps, the duration, fights,
kills, coin and guild XP, each slot's XP and level reached, the loot with its quality in words, and the boons.
The numbers come from `RunTally`, which keeps the run's `XpGained`, `LootDropped` and `RunFinished` as the
timeline lets them out. Under it, whichever run-end choice the sim waits on, talent picks before the invite,
and Continue (`AcknowledgeSummary`), disabled while one waits. The sim asks a run-end `TalentPick` only with
auto-pick on (spec 08's change log, task 1.7.1), so a player with it off picks tiers on the hero sheet (task
4.5.4); `tests/app/summary.rs` turns auto-pick off after the policy has asked one.

A script with `"answer_with_ui": true` presses the first enabled button of each overlay or summary choice
through `UiEvent`, and `press_continue` presses Continue; `expect_answered_by_ui` checks the kinds.
`scripts/choices.json` (seed 1, auto-pick off) answers a boon, an event, a vendor and the invite that way.
`just choice-shot` saves its first slate and the summary to `target/gallery/`.

**Repeat the last run** (task 5.3.3, ADR-0048 D7, `[PRES-112]`). Under the choices the summary says what comes
next and has a switch, *Repeat the last run: on/off* (`SetRepeatRuns`; Settings has the same under Play). The
setting follows auto-pick until set. With it on and no choice up, `repeat::Countdown` counts 5 s (real time, or
a script's fixed frames) and sends `AcknowledgeSummary`; back in the hub, `repeat::start_queued` sends the
`StartRun` in `Snapshot.repeat.run`, the sim's `repeat_last` rule, and the run's own `RunStarted` takes the app
in. It does not start for `Snapshot.repeat.stop` (a talent pick left to the player, the
heroes' bags and the bank over `bank_warn_count`, nothing to run) or a key pressed during the countdown, and a stop holds for the rest of
that summary; Continue still goes to the hall. `scripts/repeat.json` (`tests/app/repeat.rs`, `just smoke`) plays
three Ragefire Chasm runs from one Start and stops the fourth with a key (`press_key`, `await_text`).

## The main menu and hero creation

**The splash** (`splash`, `[PRES-132]`, issue #59) is an overlay, not a state: spawned on entering `Boot`, it stays over the menu until a click, any key, or `SPLASH_LINGER_SECS` (3 s) after `MainMenu` is entered, and clears the closing press in `PreUpdate` so nothing under it hears it. It shows `MenuArt`, one of content's `DungeonDef.art` picked by the clock once content is in, through `ArtImages` and `CoverArt` (cropped to cover its node; flat on the stub), with the game's name, the version and "Loading…" / "Click to continue". `SplashWanted::from_config` leaves it out for a script, `--check`, `--shot` and headless runs; `FatalError` removes it.

**`MainMenu`** (`[PRES-133]`, issue #59) wears the splash's `MenuArt` full-window through a `CoverArt` node
under a veil (`theme::MENU_VEIL`; flat on the stub), the game's name top centre, and on the right a Saves
`window` listing the store's slots (see Saves below) as `selectable_row_frame` rows (`MenuButton::Select`):
the guild (or the slot's label), "slot · guild level · heroes", and time played (ticks at 100 ms) and how long
ago it was saved, read by `peek` without loading the game (`menu::slot_row`). A slot that does not read says
so, and one from a newer build lists but does not load (`[SAVE-003]`). One row is picked (`MenuPicked`): the
latest save on entry, none over a game in memory that failed to save. Pressing a row picks it; pressing the
picked row again enters it. Under the list sit the pick's Export and Delete, which work for a slot that does
not load too (`[SAVE-070]`), then New game, Import and Settings (its panel over the menu). The big **Enter
game** button (`MenuButton::Continue`) goes back to the game in memory when the pick is the autosave it writes
to, or nothing (Log out from the hub keeps the game, and the menu's Settings act on it). Otherwise it opens
the picked slot, and it is greyed while the pick does not load or there is nothing to enter. New asks first
when it would replace an autosave, or a game that failed to save. A game left at hero creation by Back has no
guild, and the menu forgets it on entry. The menu is built again when a slot is written or deleted, or
another row is picked (the focus stays on the picked row). A script's `press_save: load N` presses the slot's
row, then Enter game once it is picked, and `press: "Continue"` on the menu presses Enter game (`[PRES-051]`), so scripts did not change. The version sits in the
bottom-left corner.

**`HeroCreation`** is built from `creation::form::Form`, which offers the factions that have a race, that
faction's races, the race's `allowed_classes` and the class's specs, all in content order (`[PRES-053]`). A pick
the screen does not offer is refused, and a pick upstream moves the ones below to the first offered, keeping the
class if the new race allows it and the role if the new class has it, so no state names a combination content
forbids. The screen is rebuilt from the form on each pick, the focus kept on the same pick; typing changes only
the Create button and the line saying what is wrong with the name (`[GUILD-002]`, from `name_rules`). Random draws
from the race's list for the gender, and a drawn name follows a race or gender change, where a typed one stays.
The dials step within `races.json`'s `appearance_ranges` for the chosen gender (per gender since task 5.4.3,
`[GUILD-032]`) and wrap; a race or gender with a smaller range brings a dial back inside it. The sim checks it all again; nothing here decides it.

**The preview** is a model spawned through the port with no interior, at the origin, with the camera set before it
(spec 10 §3.3): the stub's class-coloured capsule, and on wenilla the character, in underwear since starter gear
is rolled by the sim, lit by whichever map was loaded last (Eastern Kingdoms before any) or the default with no
client. Each new look is a new spawn and the old one despawned; wenilla keeps each look's skin atlas cached.

Create issues `CreateHero`. The sim then asks `StarterTrait`, shown over the screen as trait cards, and the hall
opens once it is answered. A script's `{ "press": "Label" }` presses the one enabled button saying that (two fail
the script) through the toolkit's own path, so a modal answers it, and `{ "type": "Name" }` types over the text
field key by key; `smoke` and `choices` make their hero that way, and `choices` presses the slate's card and walks
Continue, New with its question, and Back. `just creation-shot` saves the menu, creation at both sizes and the
slate to `target/gallery/`.

A saved appearance is not checked again on load. One out of range stands as the stub's capsule, and on wenilla
an unknown skin, gender or race is an `AssetFailed` and its capsule while a face or hair without art draws
without it (`idle-render-wenilla`'s README); `tests/app/creation.rs` walks a run with a saved skin of 200.

**A refused command** is a toast with the error's own text (`[PRES-111]`). `{ "expect_refused": ... }` and
`{ "expect_toast": "..." }` show it in `just smoke`; any other refusal still fails a script.

## Saves

Spec 11 §3.2's slots: three manual, `Auto`, and `AutoBackup`, which every autosave fills with the `Auto` it
replaces (`[SAVE-013]`). The store is picked at startup: a page has `WebSaveStore` (below); natively
`--saves DIR` writes files there; otherwise a headless run keeps saves in memory, and a native window writes
to the platform's data folder: `$XDG_DATA_HOME/wow-dungeon-idle/saves` or `~/.local/share/wow-dungeon-idle/saves`,
`%APPDATA%\wow-dungeon-idle\data\saves`, `~/Library/Application Support/wow-dungeon-idle/saves`, the folders
`directories::ProjectDirs` names, worked out from the environment rather than with a new crate. A file is
written to `<slot>.json.tmp`, flushed, and renamed over `<slot>.json` (`[SAVE-012]`).

**Preferences** (`saves::prefs`, task 5.4.2): the UI scale, the renderer and unit names on or off (issue #34,
`Prefs::unit_names`, default on; a record without it reads as on, so the version stays 1) and the theme (issue
#36, `Prefs::theme`, Native or Flat, default Native; a record without it reads Native) and camera shake on or
off (issue #38, `Prefs::camera_shake`, default on; a record without it reads as on; `render::send_camera_shake`
hands it to the renderer's `set_camera_shake` on the first frame and on each change) that Settings picked
are the app's, not the game's, so they sit in their own small record beside the slots and the save format does not move:
`prefs.json` in the slots' folder natively (temp file and rename, as a slot), `localStorage`'s `wdi.prefs` in
a page, memory for a headless run with no `--saves`. It is read before the renderer is picked: a renderer
named by `--renderer`, `IDLE_RENDERER` or the page's query wins, else the record's, else `[PRES-014]`'s default;
a preferred wenilla this build or machine cannot start is the stub with no refusal. `web/boot.js` reads the
record too, and skips the client preload when it prefers the stub and the page names no renderer. A record
that cannot be read (not JSON, another version, a scale outside 75–150 %) is the defaults with a warning
toast; the next press writes a good one. `tests/app/prefs.rs` restarts the app over one `--saves` folder; the
browser check: `just web-stub-build`, serve `target/web-stub`, open `?script=prefs`, then reload
`?script=prefs-check`; with `wdi.prefs` set to something unreadable, `?script=prefs-reset`.

The autosave is compact JSON, written for each of spec 11 §3.3's triggers (`[SAVE-020]`): entering the hub, a
tab, and leaving it; `RunStarted` and `RunFinished` as the player drains them; the sim's
`autosave_interval_ticks`; the window's close and the process's end; the end of an offline catch-up, and
leaving its report; and a page's hide (below). Nothing is saved while a catch-up plays, as the game is in
the sim's offline mode, so a page closed then opens to the same catch-up. A trigger sets `SaveAsked`, and
`autosave` writes in `Last`, after the frame's ticks, or at once on leaving a state; the sim never ticks
there, so no save lands inside a tick. A founded game only: hero creation is not saved. A write that fails is
tried once more, then a toast that stays says so, once for a run of failures, and play goes on (`[PRES-071]`).

A slot opens through `saves::open`: `idle_sim::save::decode`, with the migration and reconciliation it does,
a toast for what reconciliation changed (each warning is logged), and spec 11 §3.8's fallback to
`AutoBackup` for an autosave that does not parse. Any other failure leaves the menu up and every slot as it
was. The game opens into the state it was saved in (`saves::entry`): the hub, or `Run::Loading` and then the
walk, the fight (its view drawn with no `CombatStarted`), the choice's overlay, or the summary, with the
pacer at the saved tick and the router told where the run is (`Moves::resume`). `tests/app/saves.rs` opens a save
from every phase of a run and checks the state, the snapshot and the fight's frames.

### In a page

`saves::WebSaveStore` (`[SAVE-011]`) keeps every slot in IndexedDB, database `wow-dungeon-idle`, object store
`saves`, keyed by slot name (`auto`, `auto-backup`, `manual-0` to `manual-2`), each a `Uint8Array` of the save's
JSON. IndexedDB answers later and `SaveStore` answers now, so the store holds every slot in memory: boot reads
them all (the menu waits in `Boot` until it has, `boot::AwaitingSaves`), then a write lands in memory at once and
goes to IndexedDB behind it, in order. `SaveStore::poll`, each frame in `Last`, reports what the writes came
to: spec 11 §3.2's `PersistTask`.

- **Fallback.** IndexedDB missing, throwing on open, blocked, or not open within 5 s: `localStorage`, keys
  `wdi.save.<slot>`, values standard base64, and a warning toast that stays says so. A write IndexedDB refuses
  is tried once more, then goes to `localStorage` with that slot's newest bytes, and the page stays there,
  with the same warning (spec 11 §3.8). Both refusing is the autosave's own warning (`[PRES-071]`). Boot reads
  both stores and takes, slot by slot, the save written later, so the newest a fallback left wins next time;
  a write IndexedDB takes clears that slot's `localStorage` copy.
- **Page hide.** A hidden tab gets no frame (Bevy updates on a redraw, and a hidden page has none), so a save
  asked for then would never be written. `saves::keep_exit_copy` leaves the store the game encoded between
  ticks, once a second and on every autosave, and the page's own `visibilitychange` (to hidden) and `pagehide`
  handlers write it as the autosave, unless it is the autosave already. Closing or reloading the tab is a
  `pagehide`. The sim stalls while hidden, as decision D7 expects, and the return is an absence (below).
- The diagnostics panel's save row names the store, `fallback` when it is `localStorage`, and the writes in
  flight.

`tests/app/web_saves.rs` drives the app over a fake page. The browser itself, task 4.6.2's check: build
`just web-stub-build`, serve `target/web-stub`, and open `?stub=1&script=save` (a hero into Ragefire Chasm,
stopping on the walk), then go to `?stub=1&script=resume` (Continue from the menu), with IndexedDB and with
it hidden from the page.

### Export, import and manual slots

`transfer/` (spec 11 §3.3, §3.4, §3.8). Settings' **Saves** rows, in the hub and over the menu alike, have
*Export* for the game in memory; for each manual slot *Save here* (the game, pretty-printed, spec 11 §3.1),
*Export* and *Delete*; the same *Export* and *Delete* for the autosave and its backup while they hold
something; and *Import a save*. The main menu carries Export and Delete for its picked row too, and Import.
Saving over a slot that holds a save, deleting one, and importing over one each ask with a modal first.

- **Export** opens a panel over the screen: `idle_sim::save::export_bytes` of the game or the slot's bytes
  (`[SAVE-030]`), one `WDI1:` line, shown cut short. *Copy* puts it on the clipboard (`clipboard.rs`; a
  headless run holds it). *Download* in a page saves a Blob as `wdi-save-<guild>-<yyyymmdd>.txt`; natively,
  with no save dialog short of a new crate, *Save as a file* writes that name to `~/Downloads` (or
  `%USERPROFILE%\Downloads`), else `exports/` beside the platform's saves folder, and says where. A slot that
  does not read exports as it is (`[SAVE-070]`).
- **Import** reads text by *Paste* (or `Ctrl+V`): natively `wl-paste`, `xclip`, `xsel`, `pbpaste` or
  PowerShell's `Get-Clipboard`; in a page `navigator.clipboard.readText()`, which asks the player, its answer
  arriving through `transfer::inbox` a frame later. *Open a file* opens the browser's picker in a page, and
  natively lists the newest `wdi-save-*.txt` files in that folder. `idle_sim::save::import` migrates and
  reconciles it, writing nothing (`[SAVE-031]`): a refusal is its typed `ImportError`, on screen as
  "Cannot import: …" (a bad magic, bad base64 or gzip, too large, or a load error such as a newer format,
  `[SAVE-003]`); a good one previews guild, level, heroes, time played, when it was saved, whether it was
  migrated and how many things reconciliation will change. Imports go to a manual slot the player picks
  (the first empty one to start), never the autosave; the main menu also offers *Save to … and play*,
  which writes, then opens it as Load does. The bytes written are the save as exported (compact JSON).
- **A failed autosave**'s warning toast has an *Export* button, which opens the game's export (spec 11 §3.8).

`tests/app/transfer.rs` imports an `idle-headless export` of a format-1 save, imports the app's export as
`idle-headless import` does and gets the same game, shows four refused texts' errors, and confirms each
replace and delete.

### The clock and the offline report

`offline.rs` (spec 11 §3.7, spec 03 §8, spec 10 §3.2, §3.7). The app's clock is `saves::now_unix`, the one
place time is read (`[ARCH-022]`). Two things count as time away:

- **Opening a save** from the menu, by Continue or a slot's card: `now_unix` against the save's
  `last_seen_unix`. Continuing the game already in memory does not: the app was open. A test that opens an
  old fixture as it is sends `Intent::Continue { away: false }`.
- **A page back from hidden** in the hub or a run (decision D7, `[PRES-004]`): the page's own
  `visibilitychange` handler notes when it hid and that it showed again (`offline::PageReturns`), and the
  next frame, in `PreUpdate`, before any tick, takes it. Elsewhere the sim was not ticking, so nothing is
  caught up. A native window never counts: it keeps playing. A script's `{ "away": { "secs": N } }` is the
  same return, `N` seconds long.

A clock that went back, or an absence under `offline_min_seconds`, opens the game as it is, with a line in the
log. Otherwise the sim is handed the whole absence in ticks; its session clamps that to `offline_cap_hours`
and the report says so (`truncated`). The game goes to `OfflineReport`, where `run_catch_up` plays
`simulate_chunk(1000)` calls for 12 ms of each frame (`[SIM-060]`, spec 10 §7 Q4) under a progress bar. At
the end the game leaves offline mode, the autosave is written with `last_seen_unix` now, the log prints
`offline: report after N frames: <the report as JSON>`, and the cards come up: runs, clears and wipes with
where, XP and level-ups per hero, the loot under each hero by name (from what they hold and wear now, issue #33;
what randoms took or was sold since is counted), gold, candidates queued and how many wait now, and the cap's warning. Continue goes where the game
is: the hub, or the run the budget ended inside, which loads its interior again. A Continue or a script's
`dismiss_report` pressed early leaves once the report is in. The undrained events of the timeline it
replaced are dropped, and the player starts again at the game's tick.

When the budget ended inside a run, the report also offers **Go to the Guild Hall**, focused, above
**Continue the run**, with a line naming the dungeon and what an abandon keeps (`[PRES-124]`, issue #25). It
sends `AbandonRun` and `AcknowledgeSummary` through the session itself (`apply_commands` does not run in
`OfflineReport`; a refusal is toasted and kept in `CommandFailures`), drops the run's end events so the hub
does not replay them, and goes to the hub with no repeat countdown. A run-end choice still up (auto-pick off)
goes to the run summary instead, its countdown halted (`repeat::HallBound`, `Halt::Hall`), and its Continue
goes to the hall once the choice is answered. A script's `leave_to_hall` step pressed early waits for the
report as `dismiss_report` does. Ended in the hub, the report keeps its single Continue.

`tests/app/offline.rs`: a save last seen 8 h ago, mid-run, catches up over many frames and its report and tick
equal `idle_sim::offline::simulate`'s for the same save and ticks, which is what `idle-headless offline`
prints; a clock set back and a 30 s absence skip it; a 1 h cap truncates and says so; a page back from 2 h
hidden catches up from the hub and from a run, and from the menu does not; an early dismiss waits; Go to the
Guild Hall abandons the run and stays in the hub, and shows only when the budget ended inside a run. The
browser half, task 4.6.4's check: build `just web-stub-build`, open `?stub=1&script=save`, leave the page, set
the stored autosave's `last_seen_unix` back 8 h, and open `?stub=1&script=offline` (Continue into the report,
then Continue).

## Running it

```
just dev                              # a window on the stub; stops at the main menu
just dev --script smoke               # walks every state, one frame each, then exits
just smoke                            # smoke, choices, whole and fatal: no window, no GPU ([PRES-110])
cargo test -p idle-app                # the same, plus what the scripts cannot show
```

Flags: `--content DIR` (`IDLE_CONTENT`), `--data DIR` (`IDLE_DATA`), `--saves DIR`, `--renderer stub|wenilla`
(`IDLE_RENDERER`), `--seed N`, `--script smoke|fatal|check|varied|perf|choices|save|resume|offline|whole|repeat|prefs|prefs-check|prefs-reset|FILE`, `--ticker FILE`, `--check SECS`,
`--ticks-per-frame N` (the sim stepped N ticks a frame over the script's own setting; native only),
`--shot DIR` with `--shot-every SECS` (the window as `DIR/shot-NNN.png`, every 30 s by default; Bevy's
screenshot of its own surface, so nothing else on the screen; not with `--headless`), `--headless`,
`--window WxH` (the native window's size, as `2560x1440`), `--extra-models N` (below), `--arenas DUNGEON`
(below).

**`--arenas DUNGEON`** (`src/arenas.rs`, task 4.7.2) runs no game: it loads the dungeon's interior
(`deadmines`, a folder under `dungeons/`), and at each arena of its `path.json` stands eleven models on §3.6's
places at their baked floor heights, as a fight does (`scene::combat::arena_places`), takes the fight's wide
shot, and saves the window as `DIR/<dungeon>-NN-<segment>.png` under `--shot DIR` (`target/arenas` by
default). It exits when the last is saved, with an error if any asset failed. The models are the
dungeon's first pack's creature on the party's side and its last pack's on the enemy's. From WSL on the
Windows build, give `--shot` a folder under Windows' `%TEMP%` and copy the files back: a `\\wsl` path
was refused on 2026-11-03.

**On wenilla** (task 4.4.1): `just dev --renderer wenilla` builds the engine in, under `--profile wenilla`,
and on WSL draws on llvmpipe through WSLg. `just dev-win ...` is the same game as a Windows build started
from WSL, which reaches the real GPU, by the route in `crates/idle-render-wenilla/WENILLA.md`, "The Windows route";
a path given to it must be a Windows one (`wslpath -w`).

```
just dev-win                                  # the game on the RTX 4080, until the window is closed
just dev-win --script check --check 1800      # the gate: every dungeon at 4x, then exits
just dev-win --arenas deadmines --shot 'C:\Users\me\AppData\Local\Temp\arenas'   # every arena, shot
```

**`--check SECS`** (`src/check.rs`) is the fault gate, as the adapter's `probe` example's is. Every error a system returns,
the engine's included, is kept and named; every 5 s a `check:` line gives the state, the renderer's models,
effects and failed assets and, on wenilla, frame times from the adapter's `FrameStatsPlugin`. It ends when
the app exits or after `SECS`, and exits with an error for any fault, any failed asset, a script that
failed, or a script still running at `SECS`. The summary's last line ends `ok` or `FAILED`.

Each line also splits the frame's CPU time (`src/perf.rs`, task 4.4.3): `sim` is the sim's ticks,
timed inside `Session::tick`; `player` the rest of our `Update`, from `advance_sim` to the end of its
chain (dispatch, the scenes and their renderer calls, the HUD, the ticker); `ui` Bevy's UI layout and
text in `PostUpdate`. On wenilla the adapter's `render` and `main` stand beside them, so the engine's own
systems are `main` less the three. The summary repeats it for the whole run and for each phase, the
speed and the run's state (`X1 Combat`, `X4 Walk`, `Hub`, ...), and logs when the first screen came up
and the window's size in physical pixels.

**`--script perf`** (`scripts/perf.json`) runs Ragefire Chasm at 1x and again at 4x, for spec 10
§3.12's measurement. **`--extra-models N`** stands N copies of a fight's first enemy a rank behind its
back row, from the swirl to the fight's end: no v1 pack has more than 3 creatures, so 3 of them make
§3.12's 11 models. They only stand, and nothing but the renderer knows of them.

**`--script check`** (`scripts/check.json`) makes a hero, sets 4x, and runs every dungeon in unlock order
(Ragefire Chasm, Wailing Caverns, the Deadmines, Shadowfang Keep, Blackfathom Deeps, Razorfen Kraul, Scarlet Monastery: Library), answering every choice with its first enabled option that needs no payload (so a recruit a full roster would need a Dismiss for is declined), on real time. Since issue #42 it farms as a player does: Ragefire Chasm twice and every other dungeon three times in a row, a wipe allowed, because a party of one tank, one healer and three DPS cannot clear straight through on the hero's starting levels (the owner: "you have to stop and farm to get some levels to progress"). Each
dungeon unlocks the next, so its seed must hold a clear among each dungeon's runs: seed 43 (issue #44: the Armory's three runs also take `"guild_members": []`, five randoms at its floor of 35; seed 76 wipes all three on Herod, and of seeds 3, 4, 6, 7, 43 and 90 swept on the `check` script only 43 clears all eight, its one Armory clear on the third run; since issue #45's tune it also clears the Cathedral, five randoms at its floor of 34, on the second of its three runs, while seeds 3, 4, 6, 7, 12 and 90 each stop on an earlier dungeon's refused `StartRun`; since issue #46 Razorfen Downs, five randoms at its floor of 34, gets eleven runs: seed 43 wipes the first ten, at Amnennar, the Boneflayer Ghouls and the entrance packs, and clears the eleventh; I46.6's tune kept the dungeon's fresh clear rate at about a third, so three runs were too few; since issue #47 Uldaman, five randoms at its floor of 35, follows with five runs (three until I47.8's tune), and seed 43 wipes the first four, at the Stone Stewards, twice at Archaedas and at the Ancient Stone Keeper, and clears the fifth; since issue #48 Zul'Farrak, five randoms at its floor of 43, follows with three runs, and seed 43 clears the first; since issue #49 Maraudon, five randoms at its floor of 42, follows with three runs, and seed 43 wipes the first at the Thessala Hydras and clears the second (since issue #52 it clears the first and third and wipes the second at Princess Theradras); since issue #52 the Temple of Atal'Hakkar, five randoms at its floor of 45, follows with three runs, and seed 43 clears the first, then wipes at the Deep Lurkers and at Atal'alarion; since issue #53 Blackrock Depths follows, three runs of the Detention Block, five randoms at its floor of 48, which seed 43 clears on the first and third (the second wipes at Bael'Gar), then three of the Upper City, five randoms at its floor of 54, which it clears on the second (the first wipes at the first Anvilrage Marshal pack, the third at Argelmach); since issue #54 Blackrock Spire follows, four runs of Lower Blackrock Spire, five randoms at its floor of 53, which seed 43 clears on the fourth (the first three wipe at the Scarshield Warlock, Wyrmthalak and Halycon), then five of Upper Blackrock Spire, five randoms at its floor of 58, which it clears on the fifth (the first four wipe in the Stadium, at the Blackhand Elites, at Drakkisath and at the Rage Talon Dragon Guard); since issue #55 Dire Maul follows, twelve runs of East, five randoms at its floor of 54, which seed 43 clears on the twelfth (the first eleven wipe at the Fel Lashes five times, and twice each at the Wildspawn Rogues, the Warpwood Guardians and the Wildspawn Betrayer), then three of West and three of North, five randoms at their floor of 57, which it clears on the first and second of each (the third wipes at Illyanna and Ferra, and at Kromcrush); since issue #56 Scholomance follows with three runs, five randoms at its floor of 57, which it clears on the first and second (the third wipes at the Scholomance Handler); since issue #57 Stratholme follows, three runs of the Main Gate, five randoms at its floor of 55, which seed 43 clears on the second (the first and third wipe at the Plague Ghouls), then three of the Service Entrance, five randoms at its floor of 57, which it clears on the first (the second and third wipe at Ramstein the Gorger)). Seed 76 held all seven from issue #43 (the Library's three runs take `"guild_members": []`, five randoms at its level, since the hero arrives far under 33 and of seeds 1-40 only two even reach it; of issue #42's all-six seeds 25, 32, 43, 76 and 90, only 76 and 90 also clear the Library). Seed 25 held all six from issue #42 (5 of seeds 1-100 did; without the farming runs no seed in 1-2000 cleared all six) and wipes its three Library runs. Seed 639 cleared all six in one run each from issue #40 (of seeds 1-638 only 9, 36, 97, 138, 274, 355, 361, 595 and 611 reach Razorfen Kraul, and all wipe there; seed 9 cleared the first five from issue #33) (seed 45, used through issue #32, wipes in Wailing Caverns since issue #33 turned auto-equip off) (seed 1 wipes in Wailing Caverns since task 5.2.4, seed 19 since task 5.2.6, seed 12 since issue #17's preparation fight); `tests/app/check.rs` runs it on the stub,
fast-forwarded, and holds it to one summary per `StartRun` it holds. Seed 45 cleared all five from issue #32,
which added Blackfathom Deeps, to issue #33 (seed 8, used through issue #31, now wipes in Shadowfang Keep); `models_freed.rs` watches the script's first run and plays it to its last dungeon,
every run held to no model left behind, so a new dungeon needs no test there.

**`--script whole`** (`scripts/whole.json`, task 4.9.3) is the whole game once: a hero made on screen, a
few runs of each dungeon at 4x as `check` plays them (farming, issue #42), `Save here` on Slot 1 and that slot's `Load` from the menu, the game's
Export copied and imported from the menu into Slot 2 with *Save to Slot 2 and play*, and 8 h away from
the hub into the offline report and on. Seed 43 clears all twenty-four among its 93 runs, Razorfen Downs on the eleventh of its eleven, Uldaman on the fifth of its five, Zul'Farrak on the first of its three, Maraudon on the first and third of its three, the Temple of Atal'Hakkar on the first of its three, Blackrock Depths' Detention Block on the first and third of its three, its Upper City on the second of its three, Lower Blackrock Spire on the fourth of its four and Upper Blackrock Spire on the fifth of its five, Dire Maul: East on the twelfth of its twelve, West and North on the first of their three, Scholomance on the first of its three, Stratholme: Main Gate on the second of its three and the Service Entrance on the first of its three (issue #57; it cleared all twenty-two among 87 from issue #56; it cleared all twenty-one among 84 from issue #55; it cleared all eighteen among 66 from issue #54; it cleared all sixteen among 57 from issue #53; it cleared all fourteen among 51 from issue #52; it cleared all thirteen among 48 from issue #49; it cleared all twelve among 45 from issue #48; it cleared all eleven among 42 from issue #47, I47.8; it cleared all ten among 37 from issue #46; it cleared the first nine among 29 and wiped its three Razorfen Downs runs at I46.5; it cleared all nine among 26 from issue #45, its Cathedral clear on the second run; it cleared all eight among 23 from issue #44, the same seed and runs as `check`; seed 76 cleared all seven among its 20 runs from issue #43 and wipes its three Armory runs; seed 25 cleared all six among its 17 runs from issue #42; seed 639 cleared all six in one run each from issue #40, and seed 9, which cleared all five from issue #33, wipes in Razorfen Kraul; seed 45 did from issue #32 until auto-equip went off; seed 18 wipes in Blackfathom Deeps, seed 1 wipes in the Deadmines, seed 2 there too, seed 4 in Ragefire Chasm since task
5.2.4's creature scales, and seed 5, used from 5.2.4 to 5.2.5, in Wailing Caverns since task 5.2.6). It
is written for real time, as a `--check` on wenilla natively or in a page; `just smoke` runs it on the
stub with `--ticks-per-frame 50`, and `tests/app/whole.rs` holds it to a summary per run it starts and a clear of every dungeon it names. Steps it adds:
`{ "press_save": "export_game" | { "save_to": N } | { "load": N } | "load_auto" }` presses a save
button whose label repeats on screen (Settings' Export and Save here per slot, the menu's Load per
card), and `{ "await_any": [...] }` waits for any of several stages. A scripted run holds the clipboard
as a headless one does (`clipboard.rs`), so a script never overwrites the player's and a page's
paste asks no one. Give a native window `--saves DIR` so it does not write into your own slots.

**`crates/idle-app/scripts/career.json`** (task 5.6.2, by path: no page runs it) is a fresh guild's
first sittings on the stub, as a player would play them: a Protection Warrior made on screen, auto-pick on
(so Repeat is too), Ragefire Chasm started once and repeated to three runs, a key on the countdown, Wailing
Caverns the same (a wipe does not stop Repeat), 8 h
away into the offline report, and back to the Deadmines with Repeat off, three runs each started from the
hub. The absence ends inside a run that Repeat started offline and leaves recruits queued (they no longer stop
anything, issue #65); Repeat is off, so the script waits for that run's summary and starts the Deadmines itself.
Seed 21 ends on a Deadmines clear (issue #43 I43.8: the new XP curve left seed 4 stalled before the Deadmines; seed 24 also clears it, 1, 5 and 6 do not. Issue #42: seed 3, used before, wipes its Wailing Caverns runs and never unlocks the Deadmines, and of seeds 1-27 only 4, 21 and 24 end on a Deadmines clear; most stall in the hub before the Deadmines). `just smoke` runs it with a ticker and fails without a Deadmines
clear; it takes about 20 s.

**`--script varied`** (`scripts/varied.json`) is `check` with an Alliance hero, a female gnome mage with
no dial at 0, so its bodies, gear and randoms differ from `check`'s Horde party. With `check`, it is
the browser run that proves the derived asset list (task 4.7.3, `tools/asset-manifest/README.md`).
It plays `check`'s farming runs (issue #42), Razorfen Kraul and the Library included. Seed 45 was the one seed in 1-100 that ran it to its end: it clears Ragefire Chasm to Blackfathom Deeps and wipes all three Razorfen Kraul runs, which still draw the dungeon's first packs. Since issue #43 it then stops on the Library's refused `StartRun` (the Library stays locked), so its Library and Armory runs never play; no seed in 1-200 clears Razorfen Kraul here, so none runs the script to its end, and no test or smoke runs it. Seed 482 (issue #32 I32.6 to issue #42) ran one run of each dungeon to Blackfathom Deeps and wiped there, so the script then had no Razorfen Kraul run. Seed 3 cleared all four (issue #31 I31.11) and now wipes in the Deadmines; seed 22 wipes in Shadowfang Keep, seed 1 in Ragefire Chasm.

**Features:** `renderer-stub` is on by default and names what is always built, since the stub is also
the fallback (`[ARCH-031]`, `[PRES-014]`). `renderer-wenilla` adds the engine, and `just check-wenilla`
is what builds it, so `just check` stays free of it (Phase 3 D3). With it, wenilla is the default
unless `--headless` or `--renderer stub`, or the GPU probe (`idle_render_wenilla::gpu_probe`, natively)
finds no adapter, which falls back to the stub and logs why. Asking for wenilla in a build without it, or
with no adapter, is a `FatalError` that says which. A software adapter such as llvmpipe passes the probe.
In a page the boot page's WebGPU check stands in for the probe. `webgpu` is the browser build's feature:
Bevy on WebGPU, and with `renderer-wenilla` the engine's reads from plain static files.

## In a browser

```
just web                     # build target/web and serve it at http://127.0.0.1:8765/ (loopback only)
just web-build               # only build it: idle-app on wenilla for wasm32, and the content pack
just web-stub-build          # target/web-stub: the same with no engine, spec 10 §3.12's size baseline
just size                    # what each built page weighs
```

`web/boot.js` checks for WebGPU, drives the bar from the wasm's download, and reads `config.json` beside
the page (`dataRoot`, `renderer`, `contentRoot`), with the query string laid over it. The game gets them
as one query string (`AppConfig::from_query`): `?stub=1`, `?renderer=stub|wenilla`, `?content=URL`,
`?data=URL`, `?seed=N`, `?script=NAME` (a built-in one: a page has no files; `save` and `resume` are for
the saves' check), `?check=SECS`,
`?extra-models=N`. The only data
root a page can have is `/data`, as the engine fetches every client file from `{origin}/data` whatever it
is told, so the page is served at the root and another `dataRoot` is refused rather than ignored.

Boot fetches `content/index.json`, which `idle-headless content index` writes with the hash native loads
the pack to, then every file it names, all requests started at once and awaited across frames. A pack
that loads to another hash stops in `FatalError` (`[ARCH-064]`). The loader stays up until the game's
first frame past `Boot`, which it hears as `idle:scene-up` on `window`; a config the game cannot read
reaches the page as `idle:fatal`. Every `check:`, `state:` and `script failed:` line goes to the console,
so a headless browser's log reads as a native run's stdout.

## Not yet

- Native has no save or open dialog (a new crate): export files go to Downloads, and import lists what is
  there. An export file kept elsewhere imports by pasting its text.
- A save opened mid-run has no timeline behind it: a pending boon slate shows the options' own labels, not
  the offers' details, and a summary opened from a save lists no XP or loot lines, as `RunTally` follows
  events the save does not hold.
- A page keeps the game in memory while it runs: a second tab of the same page reads the slots once at its
  boot, and whichever tab writes last wins. Nothing locks a slot to one tab.
