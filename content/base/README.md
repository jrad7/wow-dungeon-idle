# content/base

The shipped content pack (spec 09). `just validate` runs
`idle-headless validate --strict content/base`; it must report zero errors and
zero warnings (`crates/idle-content/tests/content_base.rs` checks the same).

## Phase 1 minimal set (task 1.1.3)

- **Tuning:** all eight `tuning:*` tables. Combat, run, loot, guild, save values
  are the spec starting values; `level_cap` 25, talent tiers 10/15/20/25, XP
  curve to level 60 (spec 08 §3.2).
- **Classes:** Warrior (Protection, tank), Priest (Holy, healer), Mage (Fire,
  DPS) with base stats for levels 1–25 (placeholder linear curves; first
  balance pass is task 1.10.4), kits, gambits, and 2 talents per tier.
  Other classes and specs arrive with task 1.10.1.
- **Races:** all eight, each with its racial trait and 48 names per gender
  (`names/`). `allowed_classes` lists only the classes authored so far.
- **Rarity auras:** `auras/rarity.json` (task 1.6.1): `aura:rarity.uncommon`
  / `rare` / `epic`, `rarity_stat_mult_bp − 10000` on health, attack power,
  spell power and armor (spec 07 §3.4 step 7).
- **Traits:** 11 `common`, 4 `rare`, 8 racial. `bloodthirsty`, `meditative`
  and `patient` wait for task 1.10.2.
- **Boons:** 8 (2 offense, 2 defense, 2 healing, 1 utility, 1 cursed).
- **Run:** one event (`event:forgotten_shrine`), one modifier
  (`modifier:bolstering`, unlocked by clearing RFC), `policy_defaults.json`
  for all seven `ChoiceKind`s.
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
