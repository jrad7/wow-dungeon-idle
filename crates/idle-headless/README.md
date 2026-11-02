# idle-headless

Command-line front end over the sim: `play`, `run`, `replay`, `simulate`,
`validate`, `schema`, `ability`, `aura`, `content stats`, `offline`,
`export`, `import`. It is
the Phase 1 "game" and the way agents verify sim work without a GPU.

- **Specs:** 01 §4.6 (`[ARCH-050]`), 03 §9, 12.
- **Depends on:** `idle-content`, `idle-sim`.
- **Must not depend on:** Bevy, wenilla/benilla, `idle-render*`, `idle-app`.

## Subcommands

| Command | Does | Task |
|---|---|---|
| `play [--seed N] [--load FILE] [--save FILE] [--instant] [--content DIR]` | interactive text game (`help` inside): create a hero, hub views (`status`, `heroes`, `hero H`, `bank`, `dungeons`: clear counts and locked modifiers), `start`, runs that scroll their events at the speed setting (`speed 1/2/4/max`, `log full/fights/quiet`, `pause on` stops after each fight, typing during a real-time run pauses it), choices by number (`pick N dismiss H` for a full roster; with auto-pick on each choice shows as an `asked:` line, a talent pick naming its hero and tier, 1.7.5), `abandon`, `equip`/`unequip`/`sell`/`destroy`, `talents`/`talent`, `spec`, `dismiss`, `rename`, `auto on/off`, `plan`, `away DUR` (offline simulation), `save [FILE]`/`load FILE` (a load catches up the time since the save). With a file named it saves on the spec 11 §3.3 triggers: every accepted command, run end, the in-run interval, after offline time, and on quit or end of input (temp file + rename). Reads stdin line by line, so it can be scripted with `--instant` (non-terminal input is echoed; in real time a line arriving mid-run pauses it) | 1.9.2 |
| `ability ID --vs CREATURE [--class ID] [--level N] [--content DIR]` | an ability's resolved numbers from a synthetic caster with no gear or auras: the class its id names, or the creature for `ability:creature.*` (`[ABIL-051]`) | none |
| `aura ID --explain [--class ID] [--level N] [--content DIR]` | an aura's definition, its stat changes on a synthetic unit, its periodic effects' numbers (`[ABIL-051]`) | none |
| `coverage-tags [--specs DIR] [--repo DIR]` | spec tags no test names, code naming a tag no spec has, coverage per prefix (spec 12 §3.7); exit 0 clean, 1 a gap in a required prefix or an unknown tag, 2 bad usage or no specs | none |
| `validate [--strict] PACK_DIR...` | loads and validates packs (later dirs layered over earlier), prints every error/warning and the content hash; exit 0 ok, 1 errors (or warnings with `--strict`), 2 bad usage | 1.1.2 |
| `offline --save FILE --elapsed DUR [--content DIR] [--out FILE]` | loads a save, simulates `DUR` (`8h`, `30m`, `90s`) offline with its plan and cap, prints the `OfflineReport` JSON, writes the resulting save to `--out` | 1.8.2 |
| `export --save FILE [--out FILE]` | prints (or writes) a save file as one `WDI1:` export line, compacted (spec 11 §3.4) | 1.8.3 |
| `import TEXT_FILE [--content DIR] [--out FILE]` | loads a `WDI1:` export (migrate, reconcile), prints the preview JSON (guild, level, heroes, playtime, in run, last seen, `migrated_from`, warnings); writes the save JSON only with `--out`; a bad text exits 1 with its `ImportError` | 1.8.3 |
| `run --seed N [--dungeon ID]... [--race ID --class ID --spec ID] [--choices auto\|first\|wait] [--offline DUR] [--max-ticks N] [--explain] [--quiet] [--content DIR] [--script FILE [--name NAME]]` | founds a guild with one created hero (default orc protection warrior, RFC), starts the run as soon as the hub is idle (randoms fill), ticks until the summary; prints events as JSON lines and a final `{ticks, events, outcome, event_hash, state_hash}` line. A repeated `--dungeon` runs each in order, acknowledging the summary between (later dungeons unlock by clearing earlier ones). `--choices`: `auto` (default) auto-pick on; `first` auto-pick off, every choice answered with its first enabled option by a recorded `ResolveChoice` (an invite's first option accepts); `wait` auto-pick off, nothing answered after the first run starts, so the game pauses at the first choice until `--max-ticks`. `--offline DUR` acknowledges the last summary and plays DUR offline (recorded in the script's `offline`). `--explain` prints each tick's gambit traces (`# `-prefixed) before its events; `--script` writes the replay script, a golden with `--name` | 1.9.1, 1.9.4 |
| `replay [--events] [--explain] [--update] [--content DIR] SCRIPT...` | re-runs scripts; one JSON line each with hashes, outcome and golden status (`match`/`mismatch`/`stale`; stale is reported, not run); exit 1 on a mismatch; `--update` re-records `content_hash` + `expect` (`just golden-update`) | 1.9.1 |
| `simulate --dungeon ID --party-spec FILE\|ID [--runs N] [--seed-base N] [--modifiers none\|ID] [--jobs N] [--out FILE] [--table] [--dump-runs FILE] [--presets DIR] [--content DIR]` | mass simulation (spec 12 §3.5): `--runs` fresh games, run `i` seeded `splitmix(seed_base, i)`, auto-pick on, the party from a `kind: party_spec` preset (`balance/presets/`; a file with one preset or an id) started through `idle_sim::harness`, its `gear` resolved from `tuning:gear_presets` (an unknown set is an error; 1.1.7); prints or writes the aggregate report (with `party_spec_hash`, blake3 of the preset's canonical JSON, 1.9.8; `--table` as text, `--dump-runs` per-run JSON lines). Sharded over `--jobs` threads (default: all cores) with identical output | 1.9.3 |
| `balance-check [--reports DIR] [--targets FILE] [--content DIR] [--presets DIR] [--strict]` | latest unmodified report (no `modifiers`) per (dungeon, preset) vs `balance/targets.json`: `pass`/`warn`/`missing`/`skip` per line; derived metrics `<map>.max_share_bp`, `<by_spec>.dps_spread_bp`; a target with a `baseline` preset reads `<stem>_delta_bp` = baseline's `<stem>_bp` − the preset's, per dungeon (`missing` without a baseline report, 1.9.5, or when the two reports' `content.hash` differ or one is absent, naming the report(s) to re-simulate; a `runs`/`seed_base` difference is noted on the line, 1.9.7; also `missing` "preset differs" when either report's `party_spec_hash` is absent or not the hash of its preset as it is now in `--presets`, 1.9.8; a `--presets` dir or preset file that cannot be read is an error); exit 0 unless `--strict` and a warn or missing | 1.9.3 |
| `balance-diff A B [--targets FILE] [--content DIR]` | per-metric A, B, delta and B's target band | 1.9.3 |
| `balance-verify REPORT [--presets DIR] [--content DIR] [--jobs N]` | re-runs a report's simulation; exit 1 if any number differs or the content hash or the preset's hash (`party_spec_hash`, 1.9.8) changed | 1.9.3 |
| `schema [--out DIR]` | writes `<kind>.schema.json` per content kind and `pack.json.schema.json` (default `schemas/`, committed) and deletes any other `*.schema.json` there, so a removed kind's schema does not linger; `just schema` fails if it is stale | 1.1.1 |

Tests: `tests/validate.rs`, `tests/export_import.rs` (export → import → export of the v1 fixture; a bad magic writes nothing), `tests/play.rs` (scripted stdin: an RFC run played by hand, save, 8 h away, load, equip; an auto-pick wipe; pause; rejected commands; saves on quit/end of input; auto-pick answers hub recruits; real-time pacing), `tests/run_replay.rs` (run → script → replay
hashes; the `--choices`/`--offline`/repeated `--dungeon` scripts replay
to `run`'s hashes; cross-process replay stdout equal; golden statuses; the
`run --explain` trace of RFC seed 1's first fight against
`tests/golden/rfc_seed1_fight1.explain.txt`, `just golden-update --all`
regenerates it; `replay` reports `rejected`/`unapplied` command counts), `tests/simulate.rs` (report independent of `--jobs`, the spec §3.5 report shape against `tests/fixtures/report_shape.json`, `--dump-runs`, `--table`, an unknown gear set refused, `balance-check` pass/warn/missing/skip and `--strict`, baseline delta targets and the composition presets, pairs across a preset edit `missing` and `balance-verify` stale, `geared_bracket_max` in RFC, WC and DM, `balance-verify` on a real and a doctored report, `balance-diff`),
`tests/schema_conformance.rs` (spec 09 §13: every idle-content fixture,
`content/base` file and the valid test pack validates against the committed
`schemas/`; a hand-edited schema fails it. Dev-dependency `jsonschema`, no
default features, so no network/file `$ref` resolution; it lives here, not
in idle-content, because it reaches `getrandom`, which the entropy fence
keeps out of the sim crates).
