# content/base

The shipped content pack (spec 09). `just validate` runs
`idle-headless validate --strict content/base`; it must report zero errors and
zero warnings (`crates/idle-content/tests/content_base.rs` checks the same).

## Phase 1 minimal set (task 1.1.3)

- **Tuning:** all nine `tuning:*` tables. Combat, run, loot, guild, save values
  are the spec starting values; `tuning:gear_presets` (task 1.1.7) has
  the `starter` set (generation's own kit) and `bracket_blue` (task 1.9.6); `level_cap` 25, talent tiers 10/15/20/25, XP
  curve to level 60 (spec 08 §3.2).
- **Classes:** all nine v1 classes and sixteen specs of spec 05 §6 (task
  1.10.1): Warrior (Protection, Fury), Paladin (Protection, Holy,
  Retribution; Alliance only), Shaman (Restoration, Enhancement; Horde only),
  Druid (Feral, Restoration, Balance), Priest (Holy, Shadow), Mage (Fire),
  Rogue (Combat), Hunter (Marksmanship), Warlock (Affliction). Each spec has
  its kit, a default gambit list that uses every kit ability, and 2 talents
  per tier (talent auras in `auras/talents.json`). Base stats for levels
  1–25 are placeholder linear curves (first balance pass is task 1.10.4).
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
- **Events** (task 1.10.2): the six of spec 06 §3.7 (`events.json`), all in
  RFC's event table. Their fights and loot live in `events/` (Mimic,
  Wandering Brute, Lurking Ambushers, placeholder stats near RFC elites);
  the Goblin Merchant sells the four elixirs of `items/consumables.json`, and
  a chest or bonus table that drops one uses it at once (ADR-0036).
- **Run modifiers** (task 1.10.2): Bolstering, Fortified (`enemies:
  non_bosses`), Tyrannical (`bosses`), Hasty, No Resurrection (`unlock:
  none`), Venomous and Enraged (`final_boss`), unlocked by WC and DM.
  Venomous's nature damage +30% stands in for "poisons tick faster".
- **Starter gear** (task 1.1.10): `items/random_gear.json`, the `random_gear`
  pool of spec 08 §3.6: Common chest/legs/hands in cloth, leather and mail
  plus eight weapon kinds (staff, mace, shortsword, dirk, greataxe, buckler,
  shortbow, wand) for each `tuning:loot` band, at the band's lowest level.
  `items/world_drops.json`: Uncommon `random_gear` greens (ilvl 15 and 20,
  the Rare/Epic upgrade tier) that RFC's chest reference table also drops
  (spec 13 §4.4).
- **Balance gear** (task 1.9.6): `items/bracket_blue.json`, placeholder Rare
  items for `tuning:gear_presets`'s `bracket_blue` set (spec 12 `[TEST-043]`),
  in two tiers: required level 17 (RFC's max less `level_jitter`) and 23 (DM's;
  WC's level 24-25 heroes wear it too). Cloth/leather/mail head, chest, hands,
  legs, feet; Strength/Agility/Intellect neck, cloak and two rings; staff,
  mace, Intellect scepter, sword, dirk, greataxe, shield, bow, wand. Not
  `random_gear`, so no loot table or generated kit draws them.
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
  25 %). Notable loot of spec 13 §5.4/§6.4 in `items/`, chest tables in
  `loot/` (WC's includes the quest-reward stand-ins). Clearing WC unlocks
  Venomous, DM Enraged.

## Placeholders replaced in Phase 2

`dungeons/{wailing_caverns,deadmines}/creatures.json`, `items/{wailing_caverns,deadmines,random_gear,world_drops,bracket_blue}.json`
and `loot/{wailing_caverns,deadmines}.json` are hand-written stand-ins for the vmangos export
(`display_id: 0`, guessed stats); RFC has cut over (task 2.3.2). When `tools/vmangos-export` writes
`generated/creatures|items|loot/<dungeon>.json`, delete these files (same
ids in both would be a collision error, `[CONTENT-002]`). The exporter holds a dungeon's
files back until it is taken out of `held_back` in `tools/vmangos-export/creature_kits.json`,
so the two happen in one change. That file already has every kit (task 2.3.1), and a def here must
match it: `tools/vmangos-export/tests/kits.rs`. Item tags that must survive move into
`item_tags.json`, merged at export time like the kits (ADR-0045); only a
whole-definition replacement goes in `overrides/`.
