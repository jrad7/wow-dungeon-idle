# content/base

The shipped content pack (spec 09). `just validate` runs
`idle-headless validate --strict content/base`; it must report zero errors and
zero warnings (`crates/idle-content/tests/content_base.rs` checks the same).

## Phase 1 minimal set (task 1.1.3)

- **Tuning:** all ten `tuning:*` tables (`tuning:abilities`, issue #68: learned
  abilities, spec 05 §5.3; `tuning:loot.book_drop_bp` 25 with the one book,
  `item:tome_of_mastery` in `items/books.json`; every spec's `core` in `classes/`). Combat, run, loot, guild, save values
  are the spec starting values; `tuning:gear_presets` (task 1.1.7) has
  the `starter` set (generation's own kit) and `bracket_blue` (task 1.9.6); `level_cap` 60 (issue #53), talent tiers 10/15/20/25/30 (issue #31), 35 (issue #40), 40 (issue #43), 45 (issue #45), 50 (issue #47), 55 (issue #49) and 60 (issue #53), XP
  curve to level 60 (spec 08 §3.2).
- **Classes:** all nine v1 classes and sixteen specs of spec 05 §6 (task
  1.10.1): Warrior (Protection, Fury), Paladin (Protection, Holy,
  Retribution; Alliance only), Shaman (Restoration, Enhancement; Horde only),
  Druid (Feral, Restoration, Balance), Priest (Holy, Shadow), Mage (Fire),
  Rogue (Combat), Hunter (Marksmanship), Warlock (Affliction). Each spec has
  its kit, a default gambit list that uses every kit ability, and 2 talents
  per tier (talent auras in `auras/talents.json`; tiers 30 to 60 carry a `notes`
  line naming the vanilla talent each stands for). Base stats for levels
  1–25 are placeholder linear curves (first balance pass is task 1.10.4),
  26–30 extended by `just levels 30 --write` (issue #31), 31–35 by
  `just levels 35 --write` (issue #40), 36–40 by `just levels 40 --write` (issue #43),
  41–45 by `just levels 45 --write` (issue #45),
  46–50 by `just levels 50 --write` (issue #47),
  51–55 by `just levels 55 --write` (issue #49).
  Where a kit differs from the spec 05 tables (an unlock level moved for
  `[ABIL-040]`, a part not expressible yet), the ability or aura says so in
  its `notes`. Holy Priest's Dispel Magic (task 1.1.15) dispels the tank and
  itself only; Cleanse, Cure Poison and Remove Curse are not in their kits.
- **Rarity auras:** `auras/rarity.json` (task 1.6.1): `aura:rarity.uncommon`
  / `rare` / `epic`, `rarity_stat_mult_bp − 10000` on health, attack power,
  spell power and armor (spec 07 §3.4 step 7).
- **Traits:** 13 `common`, 5 `rare`, 8 racial: all of spec 07 §3.5. `brave` and
  Troll `berserking` stay timed buffs fired on crossing their threshold;
  `patient` holds its haste for as long as any ally is below 50% (task 1.1.17).
- **Boons** (task 1.10.2): 24 vanilla-themed boons, 6 offense, 5 defense,
  5 healing, 4 utility, 4 cursed (each with its curse downside), auras in
  `auras/boons.json`.
- **Missions** (issue #61, I61.2, spec 07 §3.10, §4.9): the ten starter guild
  missions in `missions.json` (rough numbers), and `loot/missions.json`'s
  `loot:mission.alchemy` (1-3 of one elixir of `items/consumables.json`). The
  board and odds tuning is `tuning/guild.json`'s `missions` block.
  Blacksmithing and Leatherworking need level 30, where the first
  `random_gear` mail and leather sit (base has no `random_gear` plate). Icons
  are client icon names; each must be a file in the 1.12 client and on the
  asset list (`just asset-derive` after a change), or it shows a placeholder.
  Recruitment Drive uses `INV_Banner_01` (1.12 has no `INV_Misc_GroupNeedMore`,
  issue #62 /fix). Gold missions pay silver to gold per hero level (rough tune).
- **Events** (task 1.10.2): the six of spec 06 §3.7 (`events.json`), all in
  RFC's event table. Their fights and loot live in `events/` (Mimic,
  Wandering Brute, Lurking Ambushers, placeholder stats near RFC elites);
  the Goblin Merchant sells the four elixirs of `items/consumables.json`, and
  a chest or bonus table that drops one uses it at once (ADR-0036).
- **Entrance events** (issue #17, I17.2, spec 06 §3.11): eight
  `event:prelude.*` in `events.json`, drawn once per run after the
  preparation fight from each dungeon's `prelude_events` (five shared at
  weight 10, the dungeon's own at 15). Each option applies run auras from
  `auras/run.json` (`aura:prelude.*`; a downside is its own `cursed` debuff).
  No gold costs and no fights: run gold is 0 at the entrance (`[RUN-027]`).
- **Run modifiers** (task 1.10.2): Bolstering, Fortified (`enemies:
  non_bosses`), Tyrannical (`bosses`), Hasty, No Resurrection (`unlock:
  none`), Venomous and Enraged (`final_boss`), unlocked by WC and DM.
  Venomous's nature damage +30% stands in for "poisons tick faster".
- **Starter gear** (task 2.3.6, D3): the `random_gear` pool of spec 08 §3.6 is
  real items, tagged in `tools/vmangos-export/item_tags.json`: vendor whites in
  cloth, leather and mail plus the weapon kinds, greens at a band floor with no
  white, and world-drop greens as the Rare/Epic upgrade tier. The real greens of
  ilvl 15-20 are also in RFC's chest reference table (spec 13 §4.4).
  `items/random_gear.json` holds only the stand-ins for floors vanilla leaves
  empty, each with its reason in `source.notes`. The `[30,34]` band came with
  the level-30 cap (issue #31) and `[35,39]` with the level-35 cap (issue
  #40), `[40,44]` with the level-40 cap (issue #43), `[45,49]` with the
  level-45 cap (issue #45), `[50,54]` with the level-50 cap (issue #47),
  `[55,59]` with the level-55 cap (issue #49) and `[60,64]` with the level-60
  cap (issue #53):
  each holds only items at its floor, required level 30, 35, 40, 45, 50, 55 and 60 (the `[30,34]` whites at 31-32 could join now that heroes
  pass 30). `[35,39]` is greens and stand-ins, as no vendor white has required
  level 35; `[40,44]` is three vendor whites (two-hand mace, staff, wand), nine
  greens and five stand-ins (leather chest and hands, mail chest, bow, shield);
  `[45,49]` is ten vendor whites (cloth, leather and mail chest, hands and legs,
  and a shield) and seven weapon stand-ins (two-hand mace, sword and staff,
  one-hand sword and mace, wand, bow), as vanilla has no non-random weapon
  below Rare at 45; `[50,54]` is three cloth greens (chest, hands, legs), a
  mail green (hands), a vendor white one-hand mace and twelve stand-ins
  (leather chest, hands and legs, mail chest and legs, a shield, and every
  weapon kind but the mace); `[55,59]` is seven greens (cloth chest and legs,
  leather chest and legs, a one-hand sword, a bow, a two-hand mace) and ten
  stand-ins (cloth, leather and mail hands, mail chest and legs, a shield, a
  one-hand mace, a staff, a two-hand sword, a wand); `[60,64]` is seventeen
  "Forgeguard's" stand-ins, one per slot the other bands fill, as vanilla's only
  non-random items at required level 60 below Rare are the stat-less Twilight
  Cultist disguise and GM test gear. No band holds plate.
- **Balance gear** (task 2.3.6, D3): `tuning:gear_presets`'s `bracket_blue` set
  (spec 12 `[TEST-043]`) is the best real item per slot at required level 17 or
  below, 23 or below, 25 or below (added for the level-30 cap, issue #31),
  26-27 (for Blackfathom Deeps, issue #32), 31-32 (Razorfen Kraul, issue #40), 33-36 (the
  Library, issue #43), 37-39 (the Armory, issue #44) 40-41 (the Cathedral, issue #45) 42-46 (Uldaman, issue #47) 47 (Zul'Farrak, issue #48) 48-50 (Maraudon, issue #49) 51-54 (the Temple of Atal'Hakkar, issue #52) 55 and 58 (the two parts of Blackrock Depths, issue #53) and 59 (both parts of Blackrock Spire, issue #54: Timbermaw Brawlers and Golden Mantle of the Dawn) and 56-57 (Dire Maul: East, issue #55: 46 items, Kromcrush's Chestplate among them; five level-58 items it outwears left the set), Rare where vanilla has one and Uncommon where it does not; an
  item no spec wears over its other choices is left out. `items/bracket_blue.json` holds only the head and neck stand-ins, as
  vanilla has none in reach. Not `random_gear`, so no generated kit draws them.
- **Boss loot floor** (issue #50, spec 08 `[PROG-062]`): every `dungeon.json`
  names a `boss_loot_floor`, the one-pick pool its clear chest draws from
  (`loot:<prefix>.boss_drops` or `.chest_greens`). A boss kill whose own table
  gave no Uncommon+ equipment rolls it once, so every boss gives an item.
- `policy_defaults.json` covers all seven `ChoiceKind`s.
- **Ragefire Chasm:** `dungeons/ragefire_chasm/` (13 segments, 4 bosses, 8
  trash packs), creature kits in `abilities/creatures/`. Creatures, items and
  creature loot are exported into `generated/` (task 2.3.2); `loot/` holds only
  the authored chest and its reference table of the six boss drops and the
  world-drop greens (spec 13 §4.4).
- **Wailing Caverns and Deadmines** (task 1.10.3): `dungeons/wailing_caverns/`
  (17 segments, 8 bosses, 12 trash packs in three zones, Mutanus as the final
  boss) and `dungeons/deadmines/` (13 segments, 7 boss nodes including the
  Sneed's Shredder → Sneed sequence and Cookie as the epilogue after the
  clear node, 12 trash packs). Creature kits in
  `abilities/creatures/{common,wailing_caverns,deadmines}.json`, their auras
  in `auras/{creatures_common,wailing_caverns,deadmines}.json`, creature
  gambit lists in `gambits/`. Boss mechanics use pack `opening_auras`:
  Cobrahn's serpent form (`gambit_override`), Mutanus's enrage, Mr. Smite's
  two phases, VanCleef's inactive Blackguards (`activate` at 50 %, enrage at
  25 %). Creatures, items and creature loot are exported into `generated/`
  (task 2.3.4); `loot/` holds only the authored chests and their reference
  tables of spec 13 §5.4/§6.4's boss drops of Uncommon or better, as a chest
  promises an Uncommon (WC's includes the quest-reward stand-ins, and those no
  table reaches are exported through `tools/vmangos-export/extra_items.txt`).
  Clearing WC unlocks Venomous, DM Enraged.
- **Shadowfang Keep** (spec 14 §4, issue #31): its 26 creatures (8 bosses,
  18 trash) are exported into `generated/*/shadowfang_keep.json` from the
  kits in `tools/vmangos-export/creature_kits.json` (I31.8); their abilities,
  auras and gambit lists are in `{abilities/creatures,auras,gambits}/shadowfang_keep.json`.
  The Ragetooth's low-health rage, Springvale's Devotion Aura and Holy Light
  and Arugal's threat wipe (Shadow Port) are gambits. `dungeons/shadowfang_keep/`
  (I31.9) has 17 segments in five zones, the eight bosses in the vanilla walk
  order with Archmage Arugal as the clear node, 14 trash packs, and a walk
  `just path-author` generated (two `links` in `tools/path-author/dungeons.json`
  join the upper keep). The boss packs' `opening_auras` in
  `auras/shadowfang_keep.json` carry Odo's Howling Rage at 75/45/25 % and
  Nandos's three inactive worgs (`activate` at 50 %, enrage at 25 %, as
  VanCleef). `loot/shadowfang_keep.json` holds the chest and its table of the
  boss drops. Its own prelude is `event:prelude.dalaran_ward`; clearing it
  unlocks Cursed (enemies +30 % shadow damage).
- **Blackfathom Deeps** (spec 14 §5, issue #32): its 27 creatures (7 bosses,
  20 trash) are exported into `generated/*/blackfathom_deeps.json` from the
  kits in `tools/vmangos-export/creature_kits.json` (I32.3); their abilities,
  auras and gambit lists are in `{abilities/creatures,auras,gambits}/blackfathom_deeps.json`.
  Shared abilities are reused where the dump names the same spell (Disarm,
  Curse of Weakness, Shadow Bolt, Lightning Bolt, Frostbolt, Tendon Rip, Sleep,
  Poison Cloud, Heavy Strike). Lorgus Jett's Lightning Shield is a gambit whose
  aura zaps each attacker (Thorns' pattern). `dungeons/blackfathom_deeps/`
  (I32.4) has 18 segments in five zones (path-author split two approaches),
  the seven bosses in the vanilla order with Aku'mai as the clear node, and 14
  trash packs; its generated `path.json` needs two config links and a stand-in
  for Old Serra'kis, who spawns under water (`tools/path-author/dungeons.json`). The boss packs'
  `opening_auras` in `auras/blackfathom_deeps.json` carry Ghamoo-ra's shell
  (armor +50 %), Old Serra'kis's frenzy below 50 % and Aku'mai's enrage below
  30 %. `loot/blackfathom_deeps.json` holds the chest and its table of the boss
  drops. Its own prelude is `event:prelude.argent_guard`; clearing it unlocks
  Frigid (enemies +30 % frost damage).
- **Razorfen Kraul** (spec 14 §6, issue #40): its 32 creatures (6 bosses, 26
  trash) are exported into `generated/*/razorfen_kraul.json` from the kits in
  `tools/vmangos-export/creature_kits.json` (I40.4); their abilities, auras and
  gambit lists are in `{abilities/creatures,auras,gambits}/razorfen_kraul.json`.
  Shared abilities are reused where the dump names the same spell (Lightning
  Bolt, Frostbolt, Shadow Bolt, Renew, Healing Wave, Net, Dominate Mind,
  Devotion Aura, Chain Bolt, BFD's Heal, Heavy Strike). The totems are
  abilities on their casters (Healing Ward a heal over time, Elemental
  Protection a party aura, Lava Spout a fire hit); `Summon` stays unused.
  `dungeons/razorfen_kraul/` (I40.5) has the six bosses with Charlga
  Razorflank as the clear node, four zones and 16 trash packs. Its walk is
  path-author's: 17 segments (the tool split Aggem's and Agathelos's
  approaches), 2904 ticks, no links, and an exit the config names 9.6 yards
  past Charlga, whose terrace leaves no room for the tool's own. The boss packs'
  `opening_auras` in `auras/razorfen_kraul.json` wake Aggem Thorncurse's
  waiting Raging Agam'ar below 50 % and enrage Agathelos below 30 %.
  `loot/razorfen_kraul.json` holds the chest and its table of the boss drops.
  Its own prelude is `event:prelude.mebok_mizzyrix`; clearing it unlocks
  Thorned (every enemy pricks its melee attackers with nature damage,
  `ability:modifier.thorns`).
- **Scarlet Monastery: Library** (spec 14 §7, issue #43): its 9 creatures (2
  bosses, 7 trash) are exported into `generated/*/scarlet_monastery_library.json`
  from the kits in `tools/vmangos-export/creature_kits.json` (I43.5). Map 189
  holds all four Scarlet Monastery wings, so the exporter row's `spawn_bounds`
  (tile 32_31) keeps only the Library's 78 spawns. Their abilities, auras and
  gambit lists are in
  `{abilities/creatures,auras,gambits}/scarlet_monastery_library.json`. Shared
  abilities are reused where the dump names the same spell (Hammer of Justice,
  BFD's Heal, Shoot, Fireball, Renew, Thrash, Heavy Strike). Polymorph is
  `asleep` and Silence an interrupt (there is no silence flag); Arcanist Doan's
  Arcane Bubble (immune to every school) and Detonation are in no gambit list:
  his pack's opening aura fires them below 50 % health (I43.6).
  `dungeons/scarlet_monastery_library/` (I43.6) has the two bosses with
  Arcanist Doan as the clear node, four zones and 15 trash packs. Its walk is
  path-author's: 11 segments, 766 ticks, no links, one WMO on one tile (the
  spawn box keeps the other wings out of the scene). The walk is short, so
  `encounter_pacing` is 40–90 steps for about 9 trash fights a run.
  `aura:boss.doan.arcane_bubble` in `auras/scarlet_monastery_library.json`
  raises Doan's bubble and fires Detonation below 50 %.
  `loot/scarlet_monastery_library.json` holds the chest and its table of the
  boss drops. Its own prelude is `event:prelude.scarlet_deserter`; clearing it
  unlocks Zealous (every enemy heals for 50 % more).
- **Scarlet Monastery: Armory** (spec 14 §8, issue #44): its 8 creatures (Herod,
  the one boss, and 7 trash) are exported into
  `generated/*/scarlet_monastery_armory.json` from the kits in
  `tools/vmangos-export/creature_kits.json` (I44.3). It is the second dungeon on
  map 189: its exporter row's `spawn_bounds` (tile 32_28) keeps only the
  Armory's 67 spawns, and does not overlap the Library's box. Their abilities,
  auras and gambit lists are in
  `{abilities/creatures,auras,gambits}/scarlet_monastery_armory.json`. Shared
  abilities are reused where the dump names the same spell (Fireball, Fire
  Shield, Defensive Stance, Disarm, Devotion Aura, Holy Light, Shield Bash,
  Cleave). New: Improved Blocking (a short self cut to physical damage taken),
  the Evoker's Flamestrike, and Herod's Whirlwind (the whole party) and Rushing
  Charge (one hero).
  `dungeons/scarlet_monastery_armory/` (I44.4) has Herod as the one boss and the
  clear node, four zones and 14 trash packs. Its walk is path-author's: 11
  segments, 756 ticks, no links (the stairs down to the Footman's Armory, up
  again and down to Herod are on the grid), one WMO over two tiles. As the
  Library's, `encounter_pacing` is 40–90 steps for about 9–10 trash fights a
  run. Herod's pack opening aura `aura:boss.herod.enrage_trigger` in
  `auras/scarlet_monastery_armory.json` enrages him below 30 %, once.
  `loot/scarlet_monastery_armory.json` holds the chest and its pool: Herod's
  drops are all Rare, so the chest's Uncommons are the wing's trash world
  drops. Its own prelude is `event:prelude.scarlet_quartermaster`; clearing it
  unlocks Bulwark (every enemy takes 15 % less physical damage).
- **Scarlet Monastery: Cathedral** (spec 14 §9, issue #45): its 8 new creatures
  (Fairbanks, Mograine and Whitemane, the bosses, and 5 trash) are exported into
  `generated/*/scarlet_monastery_cathedral.json` from the kits in
  `tools/vmangos-export/creature_kits.json` (I45.4). It is the third dungeon on
  map 189: its exporter row's `spawn_bounds` (tiles 29_29 and 29_30) keeps only
  the Cathedral's 100 spawns. The Myrmidon and Defender (the Armory's) and the
  Monk and Chaplain (the Library's) are spawned here too but keep their own
  wings' kits and scales (one kit per vmangos entry, spec 14 §3.2 "Reused
  creatures"). Abilities, auras and gambit lists are in
  `{abilities/creatures,auras,gambits}/scarlet_monastery_cathedral.json`.
  Shared abilities are reused where the dump names the same spell (Battle
  Shout, Fire Shield, Slow, Frostbolt, Terrify, Power Word: Shield, Hammer of
  Justice, Holy Smite, Dominate Mind). New: the Sorcerer's Blizzard (the whole
  party), the Champion's Holy Strike, the Abbot's and Whitemane's heals,
  Fairbanks' Curse of Blood (physical damage taken up) and self-heal,
  Mograine's Crusader Strike, and Whitemane's Deep Sleep (the shared Sleep aura
  on the whole party) and Scarlet Resurrection (a dead ally back at half
  health).
  `dungeons/scarlet_monastery_cathedral/` (I45.5) has two boss nodes,
  Fairbanks' then Mograine and Whitemane's (the clear node), three zones and 12
  trash packs. Its walk is path-author's: 11 segments, about 690 ticks, no links
  (the courtyard steps and the dais are on the grid), one WMO over two tiles.
  The walk is shorter than the Armory's, so `encounter_pacing` is 34–76 steps
  for about 8.5 trash fights a run. In `auras/scarlet_monastery_cathedral.json`,
  Fairbanks' pack opening aura heals him once below 25 %. In the finale
  Whitemane starts inactive: Mograine's opening aura marks the party at the
  start of the fight with `aura:boss.whitemane.watch`, whose `on_enemy_died`
  trigger activates her when Mograine dies. An inactive unit cannot hold an aura
  of its own, so the trigger lives on the heroes. Below 50 % her gambit list
  casts Deep Sleep and then Scarlet Resurrection on Mograine, each once on a
  fight-long cooldown. `loot/scarlet_monastery_cathedral.json` holds the chest:
  Fairbanks' Uncommons and the wing's trash world drops. Its own prelude is
  `event:prelude.scarlet_confessor`; clearing it unlocks Fervent (every enemy
  takes 25 % less damage once below 30 % health).
- **Razorfen Downs** (spec 14 §10, issue #46): its 22 creatures (16 trash, the
  five bosses and the Frost Spectre) are exported into
  `generated/*/razorfen_downs.json` from the kits in
  `tools/vmangos-export/creature_kits.json` (I46.2, I46.3). Map 129 holds only
  this dungeon, so its exporter row has no `spawn_bounds`. Abilities, auras and
  gambit lists are in `{abilities/creatures,auras,gambits}/razorfen_downs.json`.
  `dungeons/razorfen_downs/` (I46.4) has five boss nodes: Tuten'kash at the
  gong and Plaguemaw on the lower halls' floor, both on `bosses` stand-in
  points because neither has a spawn row, then Mordresh, Glutton and Amnennar
  (the clear node); four zones and 16 trash packs. Its walk is path-author's:
  17 segments, about 2260 ticks, no links (the bone spiral is on the grid), so
  `encounter_pacing` is 130–250 steps for about 8.6 trash fights a run. In
  `auras/razorfen_downs.json` the boss packs' opening auras give Tuten'kash his
  poison proc, Glutton his Disease Cloud (an `on_tick` trigger firing
  `ability:creature.disease_cloud` on the party), Plaguemaw his stacking
  Withered Touch, and Amnennar the trigger that wakes his two `optional` Frost
  Spectres at 50 % health. `loot/razorfen_downs.json` holds the chest: the
  bosses' three Uncommons. Its own prelude is `event:prelude.belnistrasz`;
  clearing it unlocks Plagued (a fifth of enemy hits give a stacking nature
  disease).
- **Uldaman** (spec 14 §11, issue #47): its 29 creatures (18 trash, the nine
  boss units and Archaedas' two statue kinds) are exported into
  `generated/*/uldaman.json` (I47.4, I47.5). Map 70 holds only this dungeon, so
  its exporter row has no `spawn_bounds`. `dungeons/uldaman/` (I47.6) has seven
  boss nodes: Revelosh, the Lost Dwarves (Baelog, Eric and Olaf as one pack of
  three), Ironaya, the Ancient Stone Keeper, Galgann Firehammer, Grimlok and
  Archaedas (the clear node); four zones and 17 trash packs, the Chamber of
  Khaz'mul sharing the Hall of the Crafters' table. Its walk is path-author's:
  19 segments, about 2810 ticks, the longest yet, no links. In
  `auras/uldaman.json` the Stone Keeper's opening aura fires
  `ability:creature.sand_storms` on the party every 3 s, and Archaedas' wakes
  his two Earthen Guardians and the Vault Warder (`inactive_at_start`,
  `optional`) at 50 % health. `loot/uldaman.json` holds the chest: the bosses'
  five Uncommons. Its own prelude is `event:prelude.stone_watcher`; clearing it
  unlocks Awakened (each fallen packmate makes the rest hit 10 % harder, up to
  four stacks).
- **Zul'Farrak** (spec 14 §12, issue #48): its 30 creatures (14 trash, five of
  them the pyramid's event-only waves, the thirteen boss units and three wave
  kinds) are exported into `generated/*/zul_farrak.json` (I48.2, I48.3). Map 209
  holds only this dungeon, so its exporter row has no `spawn_bounds`. It is the
  first outdoor dungeon: map 209 is a tiled map of open desert, and
  `interior.wmo` is the city gate the walk starts at. `dungeons/zul_farrak/`
  (I48.4) has seven boss nodes: Theka the Martyr, Antu'sul, Witch Doctor
  Zum'rah, Hydromancer Velratha, Gahz'rilla (at the gong; no spawn), Nekrum and
  Sezz'ziz then Sergeant Bly's crew (one node of two packs back to back), and
  Chief Ukorz and Ruuzlu (the clear node); between the fifth and sixth, the
  fixed event `event:zf.pyramid_stairs` fights the stair waves (three packs
  in turn, or one bigger charge). Four zones and 15 trash packs. Its walk is
  path-author's: 19 segments, about 3130 ticks, no links. In
  `auras/zul_farrak.json` Antu'sul's opening aura wakes his two Servants at
  50 % health and Zum'rah's his two Zombies and Dead Hero at 75 % (all
  `inactive_at_start`, `optional`). `loot/zul_farrak.json` holds the chest:
  Gahz'rilla Fang and the city's trash Uncommons. Its own prelude is
  `event:prelude.tranrek`; clearing it unlocks Scorching Sun (every hero's
  healing taken −20 % for the run).
- **Maraudon** (spec 14 §13, issue #49): one dungeon for vanilla's three
  wings. Its 32 creatures (22 trash, eight bosses and two wave kinds) are
  exported into `generated/*/maraudon.json` (I49.4–I49.6). Map 349 (client
  folder `Mauradon`) holds only this dungeon, so its exporter row has no
  `spawn_bounds`. `dungeons/maraudon/` (I49.7) enters by the purple entrance
  and has eight boss nodes: Lord Vyletongue (the Wicked Grotto), Noxxion and
  Razorlash (Foulspore Cavern), Celebras the Cursed (the central caverns),
  then Landslide, Tinkerer Gizlock, Rotgrip and Princess Theradras (Earth Song
  Falls; the clear node). Four zones and 17 trash packs. Its walk is
  path-author's: 22 segments, about 6160 ticks, the longest yet, with six
  links and four boss stand-ins where the nav grid breaks up (the seam into
  the orange wing, the way down into the falls, the lake; spec 14 §13.1). In
  `auras/maraudon.json` Noxxion's, Celebras' and Landslide's opening auras
  each wake three adds at 50 % health (`inactive_at_start`, `optional`), and
  Theradras' Dust Field hits the party every 3 s. `loot/maraudon.json` holds
  the chest: every Uncommon the caverns drop. Its own prelude is
  `event:prelude.cavindra`; clearing it unlocks Overgrowth (every enemy heals
  a quarter of its attack power every 2 s).
- **The Temple of Atal'Hakkar** (spec 14 §14, issue #52): the Sunken Temple.
  Its 36 creatures (18 trash, fifteen boss units and three event adds) are
  exported into `generated/*/sunken_temple.json` (I52.2–I52.5). Map 109 holds
  only this dungeon, so its exporter row has no `spawn_bounds`.
  `dungeons/sunken_temple/` (I52.6) walks the scripted order through twelve
  boss nodes: Atal'alarion (the pit), the six Atal'ai defenders one node each
  round the balconies (Hukku, Loro, Gasher, Zolo, Zul'Lor, Mijan), Jammal'an
  and Ogom (the Lair of the Chosen), Dreamscythe and Weaver (the middle level),
  the Avatar of Hakkar, Morphaz and Hazzas, and the Shade of Eranikus (the
  clear node). Before the Avatar, the fixed event `event:st.eternal_flames`
  fights the flames' two waves in turn (or one bigger rush). Four zones and 17
  trash packs. In `auras/sunken_temple.json` Eranikus' opening aura wakes his
  three Nightmare Whelps at 50 % health (`inactive_at_start`, `optional`).
  `loot/sunken_temple.json` holds the chest: Ogom's three Uncommon weapons,
  the only Uncommons the temple exports. Its own prelude is
  `event:prelude.itharius`; clearing it unlocks Nightmare (a tenth of enemy
  hits stun the hero hit for 2 s).
- **Blackrock Depths: Detention Block** (spec 14 §15, issue #53): the first
  map split into two dungeons (spec 14 §3.2). Map 230 is cut at the
  Shadowforge Lock: this part is everything a party reaches from the portal
  without the Lock's bridge, and Blackrock Depths: Upper City (§16) is the
  rest. Both exporter rows carry `spawn_bounds` box lists that together hold
  every spawn on the map, each in one part; both walks start at the one
  portal. Its creatures are exported into
  `generated/*/blackrock_depths_detention_block.json` (I53.5, I53.7, I53.8).
  `dungeons/blackrock_depths_detention_block/` (I53.9) walks eight boss
  nodes: Gerstahn (the prison), Roccor and Grebmar (under the Ring of the
  Law), Loregrain (the Shadowforge bridge), Stilgiss and Verek (the vault, a
  pack of two `Boss` units), Fineous (the Hall of Crafting), Incendius (the
  Black Anvil) and Bael'Gar (the Dark Iron Highway's north end, the clear
  node). Before Loregrain, the fixed event `event:brdd.ring_of_law` fights
  the arena beasts and then one of six champions at random (or one champion
  and three beasts at once). Three zones and 15 trash packs. In
  `auras/blackrock_depths_detention_block.json` Bael'Gar's opening aura wakes
  his three Spawn at 50 % health (`inactive_at_start`, `optional`).
  `loot/blackrock_depths_detention_block.json` holds the chest: every
  Uncommon the part exports. Its own prelude is `event:prelude.franclorn`;
  clearing it unlocks Shackled (every hero −10 % haste).
- **Blackrock Depths: Upper City** (spec 14 §16, issue #53): the second part
  of map 230, everything past the Shadowforge Lock. Its creatures are exported
  into `generated/*/blackrock_depths_upper_city.json` (I53.6, I53.10, I53.11);
  it reuses the Detention Block's Anvilrage Medic. `dungeons/blackrock_depths_upper_city/`
  (I53.12) starts at the same portal, crosses the East Garrison with no fights
  and goes over the Lock's bridge, then walks ten boss nodes: Angerforge (the
  West Garrison), Argelmach (the Manufactory), Ribbly, Hurley and Plugger →
  Phalanx (the Grim Guzzler, a boss sequence), Flamelash, the Seven (three
  pairs of `Boss` units in a boss sequence), Doom'rel, Magmus and the Emperor
  with Moira (the clear node). Three zones and 13 trash packs. In
  `auras/blackrock_depths_upper_city.json` Angerforge's opening aura wakes his
  Reservists and Medic at 30 % health (`inactive_at_start`, `optional`) and
  Magmus' fires the Ironhand Guardians' Gout of Flame on the party every 3 s;
  Moira, left alone when the Emperor dies, flees, so his death ends the fight.
  `loot/blackrock_depths_upper_city.json` holds Doom'rel's Chest of the Seven
  and the clear chest, whose pool is the `random_gear` Uncommons at required
  level 55–59 (the part exports no Uncommon a party wears). Its own prelude is
  `event:prelude.lokhtos`; clearing it unlocks Firestorm (enemies deal +30 %
  fire damage).
- **Lower Blackrock Spire** (spec 14 §17, issue #54): Blackrock Spire, map 229, is the
  second map split into two dungeons (spec 14 §3.2), at the Dragonspine Door: this part is
  everything below it, and Upper Blackrock Spire (§18) everything behind it. Both exporter
  rows carry `spawn_bounds` boxes that together hold every spawn on the map, each in one part;
  both walks start at the one portal. Its creatures are exported into
  `generated/*/blackrock_spire_lower.json` (I54.2–I54.5). `dungeons/blackrock_spire_lower/`
  (I54.6) walks seven boss nodes: Omokk (the Scarshield halls), Vosh'gajin, Voone and Mother
  Smolderweb (the Smolderthorn caves, Hordemar City and the spider nest), Zigris, Halycon →
  Gizrul (a boss sequence of two packs, no restore between) and Wyrmthalak on his balcony (the
  clear node). Three zones and 16 trash packs. In `auras/blackrock_spire_lower.json` Smolderweb's
  opening aura wakes her three Spiderlings and Wyrmthalak's his Spirestone Warlord and
  Smolderthorn Berserker at 50 % health (`inactive_at_start`, `optional`); Voone and Wyrmthalak
  carry rough `aura:boss.<name>.tuning` auras. `loot/blackrock_spire_lower.json` holds the chest:
  every Uncommon the part exports. Its own prelude is `event:prelude.warosh`; clearing it unlocks
  Shrunken (every hero −10 % damage).
- **Upper Blackrock Spire** (spec 14 §18, issue #54): the second part of map 229, everything behind
  the Dragonspine Door. Its creatures are exported into `generated/*/blackrock_spire_upper.json`
  (I54.7–I54.9). `dungeons/blackrock_spire_upper/` (I54.10) starts at the same portal, crosses
  LBRS's entry halls with no fights to the door, then walks six boss nodes and two fixed event
  nodes: Emberseer behind his four Incarcerators (one pack: the party's
  `aura:boss.emberseer.watch` counts their deaths and wakes him on the fourth), the Rookery
  (`event:ubrs.rookery`: hold the eggs against two waves, or smash them and fight one larger
  pack), Solakar, Goraluk (the Hall of Blackhand), the Stadium (`event:ubrs.stadium`: three
  waves, or one rush), Gyth → Rend (a boss sequence of two packs, no restore between), The Beast
  and Drakkisath with his two Chromatic Elite Guards (the clear node, won when all three die).
  Three zones and 11 trash packs. Drakkisath and The Beast carry rough `aura:boss.<name>.tuning`
  auras. `loot/blackrock_spire_upper.json` holds the chest: the seven Uncommons the part exports
  that a hero wears. Its own prelude is `event:prelude.vaelan`; clearing it unlocks Chromatic
  Chaos (enemies +10 % haste and +10 % damage).
- **Dire Maul: East** (spec 14 §19, issue #55): Dire Maul, map 429, is the third shared map
  (spec 14 §3.2) and the first with three wings, each its own dungeon: East (§19, the Warpwood
  Quarter), West (§20, the Capital Gardens) and North (§21, Gordok Commons). They share one
  interior WMO, so each exporter row's `spawn_bounds` box keeps its wing's spawns, and each walk
  must stay inside its box. East's creatures are exported into `generated/*/dire_maul_east.json`
  (I55.2–I55.3). `dungeons/dire_maul_east/` (I55.4) walks five boss nodes from Entrance 1:
  Pusillin, Zevrim Thornhoof, Hydrospawn, Lethtendris and Pimgib (one pack of two bosses, won
  when both die) and Alzzin the Wildshaper (the clear node). Three zones and 13 trash packs. In
  `auras/dire_maul_east.json` Pusillin's opening aura wakes his three Wildspawn Imps at 50 %
  health and Hydrospawn's his three Hydrolings at 75 % (`inactive_at_start`, `optional`).
  `loot/dire_maul_east.json` holds the chest: the six Uncommons the wing exports. Its own
  prelude is `event:prelude.old_ironbark`; clearing it unlocks Felvine Rot (heroes −10 % max
  health).
- **Dire Maul: West** (spec 14 §20, issue #55): the second wing, the Capital Gardens. Its
  creatures are exported into `generated/*/dire_maul_west.json` (I55.5–I55.7).
  `dungeons/dire_maul_west/` (I55.8) walks five boss nodes from Entrance 5: Tendris Warpwood,
  Illyanna Ravenoak and her bear Ferra (one pack, won when both die), Magister Kalendris,
  Immol'thar and Prince Tortheldrin (the clear node). Three zones and 12 trash packs; the
  prison's packs are the pylons' arcane elementals (the pylon event is left out). In
  `auras/dire_maul_west.json` Immol'thar's opening aura wakes his two Eyes at 50 % health
  (`inactive_at_start`, `optional`), and `aura:boss.tendris.tuning` holds Tendris at 70 % of
  his exported damage. `loot/dire_maul_west.json` holds the chest: the nine Uncommons the wing
  exports. Its own prelude is `event:prelude.shendralar_ancient`; clearing it unlocks Arcane
  Surge (enemies +30 % arcane damage).
- **Dire Maul: North** (spec 14 §21, issue #55): the third wing, Gordok Commons. Its creatures
  are exported into `generated/*/dire_maul_north.json` (I55.9–I55.10).
  `dungeons/dire_maul_north/` (I55.11) walks six boss nodes from Entrance 6: Guard Mol'dar,
  Stomper Kreeg, Guard Fengus, Guard Slip'kik, Captain Kromcrush, and King Gordok with Cho'Rush
  the Observer (one pack, won when both die, the clear node). Two zones and 8 trash packs; the
  Gordok tribute is left out. In `auras/dire_maul_north.json` Kromcrush's opening aura wakes his
  two Gordok Reavers at 50 % health (`inactive_at_start`, `optional`).
  `loot/dire_maul_north.json` holds the chest: the ten Uncommons the wing exports. Its own
  prelude is `event:prelude.knot_thimblejack`; clearing it unlocks Gordok Brew (heroes +10 %
  damage done and +15 % damage taken).
- **Scholomance** (spec 14 §22, issue #56): the Barovs' crypt school under Caer Darrow, map 289
  of its own. Its creatures are exported into `generated/*/scholomance.json` (I56.2–I56.5).
  `dungeons/scholomance/` (I56.6) walks twelve boss nodes over four floors: Jandice Barov,
  Kirtonos the Herald (no spawn row: a stand-in by the Brazier of the Herald), Rattlegore,
  Marduk Blackpool then Vectus (one node, no restore), Ras Frostwhisper, the Great Ossuary's
  six one node each, and Darkmaster Gandling (a stand-in in the Ossuary's centre, the clear
  node). Four zones and 15 trash packs. In `auras/scholomance.json` Jandice's and Gandling's
  opening auras wake three Illusions and three Risen Guardians at 50 % health
  (`inactive_at_start`, `optional`). Scholomance exports no Uncommon, so
  `loot/scholomance.json`'s chest draws from its Rares (`loot:scholo.boss_drops`). Its own
  prelude is `event:prelude.eva_sarkhoff`; clearing it unlocks Bonechill (heroes' armor
  −20 %).
- **Stratholme: Main Gate** (spec 14 §23, issue #57): Stratholme is one map (329) split in two
  by `spawn_bounds` boxes, as Blackrock Depths and Blackrock Spire are, but with a door each:
  the Main Gate (§23, the "live" side: the streets and the Scarlet Bastion) and the Service
  Entrance (§24, the "dead" side: Elders' Square, the Gauntlet and Baron Rivendare). Both share
  the whole city as their scene. The Main Gate's creatures are exported into
  `generated/*/stratholme_main_gate.json` (I57.2–I57.4). `dungeons/stratholme_main_gate/`
  (I57.5) walks seven boss nodes from the main gate's left entrance: The Unforgiven and Timmy
  the Cruel (no spawn rows: stand-ins at vmangos' summon points), Hearthsinger Forresten,
  Malor the Zealous, Cannon Master Willey, Archivist Galford, and Grand Crusader Dathrohan then
  Balnazzar (one node, no restore, the clear node). Three zones and 14 trash packs. In
  `auras/stratholme_main_gate.json` Willey's opening aura wakes three Crimson Riflemen at 75 %
  health (`inactive_at_start`, `optional`), and Dathrohan's loot is coin only
  (`overrides/loot/stratholme_main_gate.json`), so the node pays once. The Main Gate exports no
  Uncommon, so `loot/stratholme_main_gate.json`'s chest draws from its Rares
  (`loot:stratmg.boss_drops`). Its own prelude is `event:prelude.tirion_fordring`; clearing it
  unlocks Scarlet Fervor (enemies +30 % holy damage).
- **Stratholme: Service Entrance** (spec 14 §24, issue #57): the dead side, entered by the
  service entrance, with the same city as its scene. Its creatures are exported into
  `generated/*/stratholme_service_entrance.json` (I57.6–I57.8); Elders' Square's packs reuse the
  Main Gate's street undead kits as they are. `dungeons/stratholme_service_entrance/` (I57.9) walks
  six boss nodes: Magistrate Barthilas in Elders' Square, the three ziggurat bosses (Baroness
  Anastari, Nerub'enkan, Maleki the Pallid), Ramstein the Gorger (no spawn row: a stand-in at
  vmangos' home point inside the Slaughterhouse door) and Baron Rivendare, the clear node. Four
  zones and 14 trash packs. In `auras/stratholme_service_entrance.json` Ramstein's opening aura
  wakes four Black Guard Sentries at 25 % and Rivendare's three Mindless Skeletons at 50 %
  (`inactive_at_start`, `optional`); the Sentries' loot is coin only
  (`overrides/loot/stratholme_service_entrance.json`). `loot/stratholme_service_entrance.json`'s
  chest draws from its twelve Uncommons (`loot:stratse.chest_greens`). Its own prelude is
  `event:prelude.aurius`; clearing it unlocks The Baron's Clock (heroes +10 % haste, +15 % damage
  taken).

## What is real and what is authored

Since Phase 2 the dungeons' creatures, items and loot come from the pinned vmangos
snapshot (`tools/vmangos-export/SOURCE.md`) through `just export`. `generated/` is never
edited by hand: `just export-check` proves it matches the dump byte for byte, and the
export report, `tools/vmangos-export/export_report.txt`, lists everything skipped or
unmapped.

- **Exporter inputs:** the dungeon list with each map id and creature scale
  (`dungeons.json`, ADR-0048 D4), creature kits (`creature_kits.json`), item tags
  (`item_tags.json`) and extra items (`extra_items.txt`) in `tools/vmangos-export/` are hand-authored and merged at export time
  (ADR-0045). A creature's stats are tuned per dungeon there, never in `generated/`. A creature def must match its kit:
  `tools/vmangos-export/tests/kits.rs`. Only a whole-definition replacement goes in
  `overrides/`, for a dump row that is wrong for the game, with a `notes` field saying
  why. The first is `overrides/loot/maraudon.json`: it replaces `loot:noxxions_spawn`,
  which vmangos gives Noxxion's own Rares, with the dump's coin only (issue #51).
- **Authored on purpose:** creature abilities, packs and paths, the `loot:chest.*` tables,
  `loot:doomrel` (the Chest of the Seven: Doom'rel's dump row has no table, so his exporter kit
  names this one, issue #53),
  and the invented event creatures in `events/`, which have no vmangos entry. Every other
  creature has one, and a display id (`[V1-003]`).
- **Stand-ins left:** `items/{random_gear,bracket_blue}.json` only (task 2.3.6, D3), each
  saying in `source.notes` why no real item fits, and in `notes` which real item's
  `display_id` and `icon` it borrows and why (task 4.0.3). The choice went by slot, armor
  or weapon type, level and name; nobody has looked at them on a body yet.
- **Still unverified:** the WMO paths in each `dungeon.json`, confirmed in Phase 3
  (`[V1-008]`).
- **Numbers still to tune:** no real value was retuned, so the targets in
  `balance/targets.json` are unmet until Phase 5 (`backlog/completed/phase-5.md`). Class base stats
  remain placeholder curves, and so do the event creatures' stats.
