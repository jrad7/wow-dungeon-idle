# content/base

The shipped content pack (spec 09). `just validate` runs
`idle-headless validate --strict content/base`; it must report zero errors and
zero warnings (`crates/idle-content/tests/content_base.rs` checks the same).

## Phase 1 minimal set (task 1.1.3)

- **Tuning:** all eight `tuning:*` tables. Combat, run, loot, guild, save values
  are the spec starting values; `level_cap` 25, talent tiers 10/15/20/25, XP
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
  its `notes`.
- **Rarity auras:** `auras/rarity.json` (task 1.6.1): `aura:rarity.uncommon`
  / `rare` / `epic`, `rarity_stat_mult_bp − 10000` on health, attack power,
  spell power and armor (spec 07 §3.4 step 7).
- **Traits:** 11 `common`, 4 `rare`, 8 racial. `bloodthirsty`, `meditative`
  and `patient` wait for the framework decisions of backlog 1.1.9.
- **Boons** (task 1.10.2): 24 vanilla-themed boons, 6 offense, 5 defense,
  5 healing, 4 utility, 4 cursed (each with its curse downside), auras in
  `auras/boons.json`.
- **Events** (task 1.10.2): the six of spec 06 §3.7 (`events.json`), all in
  RFC's event table. Their fights and loot live in `events/` (Mimic,
  Wandering Brute, Lurking Ambushers, placeholder stats near RFC elites);
  the Goblin Merchant sells the four elixirs of `items/consumables.json`.
- **Run modifiers** (task 1.10.2): Bolstering, Fortified (`enemies:
  non_bosses`), Tyrannical (`bosses`), Hasty, No Resurrection (`unlock:
  none`), Venomous and Enraged (`final_boss`), unlocked by WC and DM.
  Venomous's nature damage +30% stands in for "poisons tick faster".
- `policy_defaults.json` covers all seven `ChoiceKind`s.
- **Ragefire Chasm:** `dungeons/ragefire_chasm/` (13 segments, 4 bosses, 8
  trash packs), creature kits in `abilities/creatures/`, boss and chest loot in
  `loot/`, the eight notable boss drops in `items/`.

## Placeholders replaced in Phase 2

`dungeons/ragefire_chasm/creatures.json`, `items/ragefire_chasm.json` and
`loot/ragefire_chasm.json` are hand-written stand-ins for the vmangos export
(`display_id: 0`, guessed stats). When `tools/vmangos-export` writes
`generated/creatures|items|loot/ragefire_chasm.json`, delete these files (same
ids in both would be a collision error, `[CONTENT-002]`) and move any kits or
loot that must survive into `overrides/`.
