//! Validator and loader branch coverage (task 1.1.8, from the review of
//! 1.1.2; `load.rs` since task 1.1.11): every diagnostic call site in
//! `validate.rs` (`err`/`warn`/`err_file`/`push` with any receiver,
//! `d.push`) and in `load.rs` (`diags.push`, `file_err`) must be reached by
//! at least one case below. Sites are listed by scanning the source; reached
//! sites are read from the `site` each diagnostic records (`#[track_caller]`,
//! test builds only).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Value, json};

use crate::error::{ContentError, Severity};
use crate::load::{PackSource, load_layers};

type Files = BTreeMap<String, Vec<u8>>;

const VALIDATE_RS: &str = include_str!("validate.rs");
const LOAD_RS: &str = include_str!("load.rs");

fn read_pack(name: &str) -> Files {
    fn walk(root: &Path, dir: &Path, out: &mut Files) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let rel = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, std::fs::read(&path).unwrap());
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/packs")
        .join(name);
    let mut out = BTreeMap::new();
    walk(&root, &root, &mut out);
    out
}

/// Every diagnostic of loading `layers` (by name) in order, errors and
/// warnings alike.
fn diagnostics(layers: &[(&str, &Files)]) -> Vec<ContentError> {
    let lists: Vec<Vec<(&str, &[u8])>> = layers
        .iter()
        .map(|(_, files)| {
            files
                .iter()
                .map(|(p, b)| (p.as_str(), b.as_slice()))
                .collect()
        })
        .collect();
    let sources: Vec<PackSource<'_>> = layers
        .iter()
        .zip(&lists)
        .map(|((name, _), files)| PackSource {
            name,
            files: files.as_slice(),
        })
        .collect();
    match load_layers(&sources) {
        Ok(db) => db.warnings().to_vec(),
        Err(list) => list,
    }
}

fn edit(files: &mut Files, path: &str, f: impl FnOnce(&mut Value)) {
    let mut v: Value = serde_json::from_slice(&files[path]).unwrap();
    f(&mut v);
    files.insert(path.to_owned(), serde_json::to_vec_pretty(&v).unwrap());
}

/// The lines of `validate.rs` that raise a diagnostic.
fn sites() -> BTreeSet<u32> {
    sites_in(VALIDATE_RS)
}

/// Lines of `src` that call a diagnostic helper with any receiver
/// (`self.err(`, `v.warn(`, `self.push(Severity::…`, `d.push(…`), outside
/// comments and outside the bodies of the helpers themselves, whose
/// `#[track_caller]` hands the location on to their caller.
fn sites_in(src: &str) -> BTreeSet<u32> {
    scan(
        src,
        &["fn push(", "fn err(", "fn warn(", "fn err_file("],
        &[
            ".err(",
            ".warn(",
            ".err_file(",
            ".push(Severity",
            ".d.push(",
        ],
        &["d.push("],
    )
}

/// Lines of `load.rs` that raise a diagnostic: `diags.push(`, `.push(Severity`
/// with any receiver, and the `file_err(` helper, outside the helper's own
/// body.
fn load_sites_in(src: &str) -> BTreeSet<u32> {
    scan(
        src,
        &["fn file_err("],
        &["diags.push(", ".push(Severity", "file_err("],
        &[],
    )
}

/// Lines containing one of `calls` (or starting with one of `starts`),
/// outside comments and outside the body of a function whose line starts
/// with one of `helpers` (the body ends at the `}` at the helper's indent).
fn scan(src: &str, helpers: &[&str], calls: &[&str], starts: &[&str]) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    let mut helper_end: Option<String> = None;
    for (l, n) in src.lines().zip(1..) {
        let t = l.trim_start();
        if let Some(end) = &helper_end {
            if l == end {
                helper_end = None;
            }
        } else if helpers.iter().any(|h| t.starts_with(h)) {
            helper_end = Some(format!("{}}}", &l[..l.len() - t.len()]));
        } else if !t.starts_with("//")
            && (starts.iter().any(|s| t.starts_with(s)) || calls.iter().any(|c| l.contains(c)))
        {
            out.insert(n);
        }
    }
    out
}

fn reached(list: &[ContentError]) -> impl Iterator<Item = u32> + '_ {
    reached_in(list, "validate.rs")
}

fn reached_in<'a>(list: &'a [ContentError], file: &'a str) -> impl Iterator<Item = u32> + 'a {
    list.iter()
        .filter(move |e| e.site.0.ends_with(file))
        .map(|e| e.site.1)
}

/// Fails with every site in `sites` not in `hit`, and every hit not listed.
fn assert_covered(file: &str, src: &str, sites: &BTreeSet<u32>, hit: &BTreeSet<u32>) {
    // A diagnostic raised from a line the scan does not list (a helper
    // without `#[track_caller]`, or a new way of reporting) would make the
    // listing incomplete.
    let unlisted: Vec<&u32> = hit.difference(sites).collect();
    assert!(
        unlisted.is_empty(),
        "{file} lines raised diagnostics but are not listed as sites: {unlisted:?}"
    );
    let missing: Vec<String> = sites
        .difference(hit)
        .map(|n| {
            format!(
                "{file}:{n}: {}",
                src.lines().nth(*n as usize - 1).unwrap().trim()
            )
        })
        .collect();
    assert!(
        missing.is_empty(),
        "{} unreached site(s):\n{}",
        missing.len(),
        missing.join("\n")
    );
}

// [ARCH-011] [CONTENT-020] every validator rule has a failing case.
#[test]
fn every_validator_site_is_reached() {
    let valid = read_pack("valid");
    let mut hit = BTreeSet::new();
    hit.extend(reached(&diagnostics(&[
        ("valid", &valid),
        ("broken", &read_pack("broken")),
    ])));
    hit.extend(reached(&diagnostics(&[
        ("valid", &valid),
        ("warn", &read_pack("warn")),
    ])));
    for case in CASES {
        let mut files = valid.clone();
        (case.edit)(&mut files);
        let list = diagnostics(&[("valid", &files)]);
        hit.extend(reached(&list));
    }
    assert_covered("validate.rs", VALIDATE_RS, &sites(), &hit);
}

// [ARCH-011] the site scan finds every spelling of a diagnostic call, not
// only `self.err(`, so a rule written another way still needs a case.
#[test]
fn site_scan_finds_every_spelling() {
    let src = "impl V<'_> {
    #[track_caller]
    fn push(&mut self, sev: Severity, id: &str) {
        self.d.push(sev, id);
    }

    fn err(&mut self, id: &str) {
        self.push(Severity::Error, id);
    }
}
fn rules(v: &mut V, d: &mut Diagnostics) {
    // self.err(\"a comment is not a site\");
    self.err(id, None, \"a\");
    v.warn(id, None, \"b\");
    self.push(Severity::Warning, id, None, \"c\");
    d.push(sev, file, None, None, \"d\");
    self.err_file(file, \"e\");
}
";
    assert_eq!(
        sites_in(src).into_iter().collect::<Vec<_>>(),
        vec![13, 14, 15, 16, 17]
    );
}

// [CONTENT-020] each case reports its error(s), raised by the validator.
#[test]
fn each_case_reports_its_errors() {
    let valid = read_pack("valid");
    let mut failed = Vec::new();
    for case in CASES {
        let mut files = valid.clone();
        (case.edit)(&mut files);
        let list = diagnostics(&[("valid", &files)]);
        let lines: Vec<String> = list.iter().map(ToString::to_string).collect();
        for want in case.want {
            let hit = list
                .iter()
                .zip(&lines)
                .any(|(e, l)| e.site.0.ends_with("validate.rs") && l.contains(want));
            if !hit {
                failed.push(format!("{}: no `{want}` in {lines:#?}", case.name));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

// [ABIL-022] ADR-0036 (a): one aura sold as two items greys both, and two
// vendors never ask at once, so neither stock is reported.
#[test]
fn a_shared_group_is_fine_for_one_aura_or_two_vendors() {
    for do_list in [
        json!([{ "vendor": { "stock": ["item:might", "item:might_too"] } }]),
        json!([
            { "vendor": { "stock": ["item:might"] } },
            { "vendor": { "stock": ["item:frailty"] } }
        ]),
    ] {
        let mut files = read_pack("valid");
        with_grouped_elixirs(&mut files);
        push_elixir(&mut files, "item:might_too", "aura:boon.might");
        set(
            &mut files,
            "events.json",
            0,
            &["options", "1", "outcomes", "0", "do"],
            do_list,
        );
        let list = diagnostics(&[("valid", &files)]);
        assert!(list.is_empty(), "{list:#?}");
    }
}

// [ABIL-022] ADR-0036 (a): auras of two different groups do not take each
// other off, so both items grey and the stock is not reported.
#[test]
fn a_stock_may_hold_auras_of_two_different_groups() {
    let mut files = read_pack("valid");
    with_grouped_elixirs(&mut files);
    set(
        &mut files,
        "auras/run.json",
        1,
        &["unique_group"],
        json!("party_aura"),
    );
    set(
        &mut files,
        "events.json",
        0,
        &["options", "1", "outcomes", "0", "do", "0"],
        json!({ "vendor": { "stock": ["item:might", "item:frailty"] } }),
    );
    let list = diagnostics(&[("valid", &files)]);
    assert!(list.is_empty(), "{list:#?}");
}

// [ABIL-023] ADR-0033: a run modifier's auras are read each fight and kept on
// no list, and combat setup gives no `Combat` one to a hero carried dead, so
// INV-AURA holds and `combat` is allowed (the sim side:
// `a_combat_on_party_aura_lasts_one_fight_and_skips_a_hero_carried_dead`).
#[test]
fn a_run_modifier_may_name_a_combat_aura() {
    let mut files = read_pack("valid");
    for field in ["on_party", "on_enemies"] {
        set(
            &mut files,
            "modifiers.json",
            0,
            &[field],
            json!("aura:warrior.battle_shout"),
        );
    }
    // The pack's own `on_enemies` aura is now unused, which is only a warning.
    let list = diagnostics(&[("valid", &files)]);
    assert!(
        list.iter().all(|d| d.severity != Severity::Error),
        "{list:#?}"
    );
}

// [PROG-052] ADR-0019: a grouped reference processes only its group's item
// entries, never its table's own references, so it is no cycle edge and
// adds one level of nesting only. A count of 255 is vmangos's maximum.
#[test]
fn grouped_references_are_not_cycle_or_depth_edges() {
    let lines = |edit: fn(&mut Files)| -> Vec<String> {
        let mut files = read_pack("valid");
        edit(&mut files);
        diagnostics(&[("valid", &files)])
            .iter()
            .map(ToString::to_string)
            .filter(|l| l.contains("loot:"))
            .collect()
    };
    // rfc.clear -> trogg group 1 -> trogg group 1 (a grouped self-reference),
    // with max_ref_depth 1: valid.
    fn grouped(f: &mut Files) {
        set(f, "tuning/loot.json", 0, &["max_ref_depth"], json!(1));
        set(
            f,
            "generated/loot/rfc.json",
            0,
            &["entries"],
            json!([
                { "item": "item:rusty_sword", "chance_bp": 500 },
                { "item": "item:rusty_sword", "chance_bp": 0, "group": 1 },
                { "reference": "loot:trogg", "chance_bp": 100, "group": 1, "count": [1, 255] },
            ]),
        );
        set(
            f,
            "generated/loot/rfc.json",
            1,
            &["entries", "0"],
            json!({ "reference": "loot:trogg", "chance_bp": 10000, "group": 1 }),
        );
    }
    assert_eq!(lines(grouped), Vec::<String>::new());
    // The same self-reference in group 0 is a cycle.
    let ungrouped = |f: &mut Files| {
        grouped(f);
        set(
            f,
            "generated/loot/rfc.json",
            0,
            &["entries", "2", "group"],
            json!(0),
        );
    };
    assert!(
        lines(ungrouped)
            .iter()
            .any(|l| l.contains("loot references form a cycle")),
        "{:?}",
        lines(ungrouped)
    );
}

// [RUN-022] ADR-0020: a gold cost of 0 or an HP cost leaves an option free;
// a gold cost above 0 on every requirement-free option does not.
#[test]
fn free_event_option_ignores_zero_gold_and_hp_costs() {
    let free_rule = "no requirement and no gold cost";
    let hits = |edit: fn(&mut Files)| {
        let mut files = read_pack("valid");
        edit(&mut files);
        diagnostics(&[("valid", &files)])
            .iter()
            .filter(|e| e.to_string().contains(free_rule))
            .count()
    };
    let free = hits(|f| {
        set(
            f,
            "events.json",
            0,
            &["options", "0", "cost"],
            json!({ "gold_copper": 0 }),
        );
        set(
            f,
            "events.json",
            0,
            &["options", "1", "cost"],
            json!({ "hp_bp": 1000 }),
        );
    });
    assert_eq!(free, 0, "gold 0 and an HP cost are free");
    let paid = hits(|f| {
        set(
            f,
            "events.json",
            0,
            &["options", "0", "cost"],
            json!({ "gold_copper": 1 }),
        );
        set(
            f,
            "events.json",
            0,
            &["options", "1", "cost"],
            json!({ "gold_copper": 1 }),
        );
    });
    assert_eq!(paid, 1, "every option costs gold");
}

// [ABIL-023] ADR-0028: an `ApplyAura` of a `Permanent` aura is an error
// wherever an effect list runs in combat (here a trigger, nested in a
// `chance` or a `conditional`, and a periodic). Boons, run modifiers, and
// consumables have their own rule and cases (ADR-0033).
#[test]
fn permanent_aura_apply_is_reported_in_triggers_and_periodics() {
    let rule = "never applied in combat";
    let mut files = read_pack("valid");
    let apply = json!({ "apply_aura": { "aura": "aura:rarity.uncommon", "on": "caster" } });
    push_item(
        &mut files,
        "auras/run.json",
        json!({
            "id": "aura:test.grants_rarity", "name": "X", "kind": "buff", "scope": "combat",
            "duration_ticks": 50,
            "periodic": { "every_ticks": 10, "effects": [apply.clone()] },
            "triggers": [
                { "on": "on_kill", "effects": [{ "chance": { "bp": 5000, "then": [apply.clone()] } }] },
                { "on": "on_kill", "effects": [{ "conditional": {
                    "condition": { "self_hp_below_bp": { "bp": 3000 } }, "then": ["interrupt"], "otherwise": [apply]
                } }] }
            ]
        }),
    );
    let mut hits: Vec<String> = diagnostics(&[("valid", &files)])
        .iter()
        .map(ToString::to_string)
        .filter(|l| l.contains(rule))
        .collect();
    hits.sort();
    assert_eq!(hits.len(), 3, "{hits:#?}");
    assert!(
        hits[0].contains("aura:test.grants_rarity: periodic.effects[0].apply_aura.aura"),
        "{hits:#?}"
    );
    assert!(
        hits[1].contains(
            "aura:test.grants_rarity: triggers[0].effects[0].chance.then[0].apply_aura.aura"
        ),
        "{hits:#?}"
    );
    assert!(
        hits[2].contains(
            "aura:test.grants_rarity: triggers[1].effects[0].conditional.otherwise[0].apply_aura.aura"
        ),
        "{hits:#?}"
    );
}

struct Case {
    name: &'static str,
    /// Applied to a copy of the valid pack.
    edit: fn(&mut Files),
    /// Substrings of diagnostic `Display` lines the edit must produce.
    want: &'static [&'static str],
}

/// Shorthand: set `items[item]` + `path` (each step an object key or an
/// array index) to `value` in one file; missing object keys are created.
fn set(files: &mut Files, file: &str, item: usize, path: &[&str], value: Value) {
    edit(files, file, |v| {
        let mut at = &mut v["items"][item];
        for p in path {
            at = match p.parse::<usize>() {
                Ok(i) if at.is_array() => &mut at[i],
                _ => &mut at[*p],
            };
        }
        *at = value;
    });
}

fn remove_item(files: &mut Files, file: &str, id: &str) {
    edit(files, file, |v| {
        v["items"].as_array_mut().unwrap().retain(|i| i["id"] != id);
    });
}

fn push_item(files: &mut Files, file: &str, item: Value) {
    edit(files, file, |v| {
        v["items"].as_array_mut().unwrap().push(item)
    });
}

/// Adds a consumable `id` whose `on_use_aura` is `aura`.
fn push_elixir(files: &mut Files, id: &str, aura: &str) {
    push_item(
        files,
        "generated/items/rfc.json",
        json!({
            "id": id, "name": "Elixir", "icon": "INV_Potion_43",
            "quality": "common", "slot_kind": "trinket", "armor_type": "none",
            "required_level": 1, "item_level": 5, "sell_price_copper": 10,
            "buy_price_copper": 50, "max_stack": 5,
            "on_use_aura": aura
        }),
    );
}

/// Puts the run auras `aura:boon.might` and `aura:boon.frailty` in one
/// `unique_group` and adds a consumable for each (`item:might`, `item:frailty`).
fn with_grouped_elixirs(files: &mut Files) {
    for i in 0..2 {
        set(
            files,
            "auras/run.json",
            i,
            &["unique_group"],
            json!("party_ap"),
        );
    }
    push_elixir(files, "item:might", "aura:boon.might");
    push_elixir(files, "item:frailty", "aura:boon.frailty");
}

/// Gives `creature:trogg` the ability `ability:creature.call`, which applies
/// `aura:creature.caller`, whose periodic effect is `periodic`.
fn with_caller(files: &mut Files, periodic: Value) {
    push_item(
        files,
        "abilities/creatures/rfc.json",
        json!({
            "id": "ability:creature.call", "name": "Call", "icon": "INV_Misc_Horn_01",
            "school": "physical", "targeting": "self_only",
            "effects": [{ "apply_aura": { "aura": "aura:creature.caller", "on": "caster" } }]
        }),
    );
    push_item(
        files,
        "auras/run.json",
        json!({
            "id": "aura:creature.caller", "name": "Caller", "kind": "hidden",
            "scope": "combat", "duration_ticks": 100,
            "periodic": { "every_ticks": 30, "effects": [periodic] }
        }),
    );
    set(
        files,
        "overrides/creatures.json",
        0,
        &["abilities"],
        json!(["ability:creature.call"]),
    );
}

const WARRIOR: &str = "classes/warrior.json";
const WARRIOR_ABILITIES: &str = "abilities/warrior.json";
const PRIEST: &str = "classes/priest.json";
const ABILITY_TUNING: &str = "tuning/abilities.json";
const DUNGEON: &str = "dungeons/rfc/dungeon.json";
const COMBAT: &str = "tuning/combat.json";
const PROGRESSION: &str = "tuning/progression.json";
const GUILD: &str = "tuning/guild.json";

/// One failing edit per validator rule that `broken/` and `warn/` do not
/// reach (spec 09 §13, 05 §7.1, 06 §5.1, 07 §5.1, 08 §4.6, 13 §7.3).
const CASES: &[Case] = &[
    // --- a dungeon's encounter pacing (spec 06 §5.1, ADR-0048 D1, [RUN-023]) ---
    Case {
        name: "encounter pacing breaks the roll rules once merged",
        edit: |f| {
            set(
                f,
                DUNGEON,
                0,
                &["encounter_pacing"],
                json!({ "min_steps_between_fights": 180, "cap_chance_bp": 10001 }),
            );
        },
        want: &[
            "dungeon:rfc: encounter_pacing.min_steps_between_fights: 180 must be < max_steps_between_fights (180)",
            "dungeon:rfc: encounter_pacing.cap_chance_bp: must be <= 10000",
        ],
    },
    // --- classes and kits (spec 04 §4.1, 05 §6, [ABIL-040]) -------------
    Case {
        name: "base_stats level twice",
        edit: |f| set(f, WARRIOR, 0, &["base_stats", "1", "level"], json!(1)),
        want: &["class:warrior: base_stats[1]: level 1 appears twice"],
    },
    Case {
        name: "class with no spec",
        edit: |f| set(f, WARRIOR, 0, &["specs"], json!([])),
        want: &["class:warrior: specs: a class needs at least one spec"],
    },
    Case {
        // The valid pack's `level_cap` is 3: the bound is the tuning cap.
        name: "pool ability unlocks too late",
        edit: |f| set(f, WARRIOR_ABILITIES, 1, &["unlock_level"], json!(4)),
        want: &[
            "spec:warrior.protection: kit[0]: `ability:warrior.heroic_strike` unlocks at level 4; pool abilities unlock by the level cap 3 [ABIL-040]",
        ],
    },
    Case {
        // [ABIL-040] (issue #68): a spec pool holds >= 8, a class >= 10.
        name: "spec and class pools too small",
        edit: |f| {
            edit(f, WARRIOR, |v| {
                let kit = v["items"][0]["specs"][0]["kit"].as_array_mut().unwrap();
                kit.truncate(7);
            })
        },
        want: &[
            "spec:warrior.protection: kit: the pool has 7 distinct abilities; a spec needs at least 8 [ABIL-040]",
            "class:warrior: specs: the spec pools hold 7 distinct abilities; a class needs at least 10 [ABIL-040]",
        ],
    },
    Case {
        name: "basic attack in a pool",
        edit: |f| {
            edit(f, WARRIOR, |v| {
                let kit = v["items"][0]["specs"][0]["kit"].as_array_mut().unwrap();
                kit.push(json!("ability:warrior.attack"));
            })
        },
        want: &[
            "spec:warrior.protection: kit[10]: `ability:warrior.attack` is the basic attack, which is in no pool [ABIL-040]",
        ],
    },
    Case {
        name: "pool ability listed twice",
        edit: |f| {
            edit(f, WARRIOR, |v| {
                let kit = v["items"][0]["specs"][0]["kit"].as_array_mut().unwrap();
                kit.push(json!("ability:warrior.rend"));
            })
        },
        want: &[
            "spec:warrior.protection: kit[10]: `ability:warrior.rend` is listed twice [ABIL-040]",
        ],
    },
    Case {
        name: "tank pool without a taunt",
        edit: |f| {
            set(
                f,
                WARRIOR_ABILITIES,
                2,
                &["effects"],
                json!([{ "damage": { "school": "physical", "kind": "melee", "flat": 1 } }]),
            )
        },
        want: &[
            "spec:warrior.protection: kit: a tank's pool needs exactly one taunt ability; has 0 [ABIL-040]",
        ],
    },
    Case {
        name: "hero kit summons",
        edit: |f| {
            set(
                f,
                WARRIOR_ABILITIES,
                1,
                &["effects"],
                json!([{ "summon": { "creature": "creature:trogg" } }]),
            )
        },
        want: &[
            "spec:warrior.protection: kit[0]: `ability:warrior.heroic_strike` summons; hero summons are not in v1",
        ],
    },
    // --- spec pools and cores ([ABIL-062], issue #68) ---------------------
    Case {
        name: "core empty",
        edit: |f| set(f, WARRIOR, 0, &["specs", "0", "core"], json!([])),
        want: &["spec:warrior.protection: core: must list at least one pool ability [ABIL-062]"],
    },
    Case {
        name: "core outside the pool, twice, not a heal",
        edit: |f| {
            set(
                f,
                PRIEST,
                0,
                &["specs", "0", "core"],
                json!([
                    "ability:priest.renew",
                    "ability:priest.renew",
                    "ability:warrior.taunt"
                ]),
            )
        },
        want: &[
            "spec:priest.holy: core[1]: `ability:priest.renew` is listed twice [ABIL-062]",
            "spec:priest.holy: core[2]: `ability:warrior.taunt` is not in the spec's kit (pool) [ABIL-062]",
            "spec:priest.holy: core[0]: `ability:priest.renew` is not a direct heal",
        ],
    },
    Case {
        name: "healer core too small",
        edit: |f| {
            set(
                f,
                PRIEST,
                0,
                &["specs", "0", "core"],
                json!(["ability:priest.lesser_heal"]),
            )
        },
        want: &[
            "spec:priest.holy: core: a healer's core needs at least 2 direct heals; has 1 [ABIL-062]",
        ],
    },
    Case {
        name: "tank core is not its taunt",
        edit: |f| {
            set(
                f,
                WARRIOR,
                0,
                &["specs", "0", "core"],
                json!(["ability:warrior.heroic_strike"]),
            )
        },
        want: &[
            "spec:warrior.protection: core: a tank's core is exactly its taunt `ability:warrior.taunt` [ABIL-062]",
        ],
    },
    // --- abilities and effects (spec 05 §7.1) ---------------------------
    Case {
        name: "attacker outside an on_hit or on_damaged trigger",
        edit: |f| {
            set(
                f,
                WARRIOR_ABILITIES,
                3,
                &["effects"],
                json!([{ "apply_aura": { "aura": "aura:warrior.shield_block", "on": "attacker" } }]),
            )
        },
        want: &[
            "ability:warrior.shield_block: effects[0]: `attacker` names a unit only in an on_hit or on_damaged trigger [ABIL-061]",
        ],
    },
    Case {
        name: "ability bounds",
        edit: |f| {
            set(f, WARRIOR_ABILITIES, 1, &["cooldown_ticks"], json!(18_001));
            set(
                f,
                WARRIOR_ABILITIES,
                1,
                &["cost"],
                json!({ "amount": -1, "percent_bp": 10_001 }),
            );
            set(f, WARRIOR_ABILITIES, 1, &["atb_reset_bp"], json!(10_000));
        },
        want: &[
            "ability:warrior.heroic_strike: cooldown_ticks: 18001 > 18000",
            "ability:warrior.heroic_strike: cost.amount: cost must be >= 0",
            "ability:warrior.heroic_strike: cost.percent_bp: must be in 0..=10000",
            "ability:warrior.heroic_strike: atb_reset_bp: must be in 0..10000",
        ],
    },
    Case {
        name: "chance bp out of range",
        edit: |f| {
            set(
                f,
                WARRIOR_ABILITIES,
                1,
                &["effects"],
                json!([{ "chance": { "bp": 10_001, "then": [
            { "damage": { "school": "physical", "kind": "melee", "flat": 1 } }
        ] } }]),
            )
        },
        want: &["ability:warrior.heroic_strike: effects[0].chance.bp: must be in 0..=10000"],
    },
    // --- auras (spec 05 §7.1, [ABIL-041]) -------------------------------
    Case {
        name: "aura duration and stacks",
        edit: |f| {
            set(f, "auras/classes.json", 0, &["duration_ticks"], json!(0));
            set(f, "auras/classes.json", 0, &["max_stacks"], json!(0));
        },
        want: &[
            "aura:warrior.shield_block: duration_ticks: must be > 0, or omitted for until-scope-end",
            "aura:warrior.shield_block: max_stacks: must be >= 1",
        ],
    },
    Case {
        name: "absorb coefficient without scaling, and a negative one",
        edit: |f| {
            let m = json!([
                { "absorb": { "amount": 10, "coef_bp": 2000 } },
                { "absorb": { "amount": 10, "scaling": "spell_power" } },
                { "absorb": { "amount": 10, "coef_bp": -1, "scaling": "spell_power" } },
            ]);
            set(f, "auras/classes.json", 0, &["modifiers"], m);
        },
        want: &[
            "aura:warrior.shield_block: modifiers[0].absorb.scaling: coef_bp and scaling come together: both set, or neither",
            "aura:warrior.shield_block: modifiers[1].absorb.scaling: coef_bp and scaling come together: both set, or neither",
            "aura:warrior.shield_block: modifiers[2].absorb.coef_bp: must be >= 0",
        ],
    },
    Case {
        name: "unique_group not in the tag lists",
        edit: |f| set(f, "auras/classes.json", 0, &["unique_group"], json!("nope")),
        want: &[
            "aura:warrior.shield_block: unique_group: `nope` is not listed in tuning:tags known_tags or party_groups",
        ],
    },
    Case {
        name: "party buff without a party group",
        edit: |f| set(f, "auras/classes.json", 1, &["unique_group"], json!("heal")),
        want: &[
            "aura:warrior.battle_shout: unique_group: party buff needs a unique_group from tuning:tags party_groups",
        ],
    },
    Case {
        name: "on_hp_below_bp out of range",
        edit: |f| {
            set(
                f,
                "auras/classes.json",
                0,
                &["triggers"],
                json!([
                    { "on": { "on_hp_below_bp": { "bp": 10_000 } }, "effects": ["taunt"] }
                ]),
            )
        },
        want: &["aura:warrior.shield_block: triggers[0].on.on_hp_below_bp.bp: must be in 1..10000"],
    },
    // --- races, names, traits (spec 07 §5.1) ----------------------------
    Case {
        name: "racial trait from another pool",
        edit: |f| {
            set(
                f,
                "races.json",
                0,
                &["racial_trait"],
                json!("trait:common_0"),
            )
        },
        want: &["race:human: racial_trait: `trait:common_0` is not in pool `racial`"],
    },
    Case {
        name: "racial trait shared",
        edit: |f| {
            set(
                f,
                "races.json",
                1,
                &["racial_trait"],
                json!("trait:racial.human"),
            )
        },
        want: &["race:orc: racial_trait: `trait:racial.human` is also the racial of race:human"],
    },
    Case {
        name: "faction cannot heal",
        edit: |f| {
            set(
                f,
                "races.json",
                1,
                &["allowed_classes"],
                json!(["class:warrior"]),
            )
        },
        want: &["no Horde race can play a Healer spec; each faction needs one"],
    },
    Case {
        name: "per-gender ranges short of a gender",
        edit: |f| {
            let one = json!({ "skin": 1, "face": 1, "hair_style": 1, "hair_color": 1, "facial_feature": 1 });
            set(
                f,
                "races.json",
                0,
                &["appearance_ranges"],
                json!({ "gender": 2, "by_gender": [one] }),
            );
        },
        want: &[
            "race:human: appearance_ranges.by_gender: 1 entries for 2 genders; needs one per gender",
        ],
    },
    Case {
        name: "names with no list",
        edit: |f| set(f, "names/human.json", 0, &["by_gender"], json!([])),
        want: &["names:human: by_gender: needs at least one name list"],
    },
    Case {
        name: "too few common traits",
        edit: |f| {
            remove_item(f, "traits.json", "trait:common_0");
            remove_item(f, "traits.json", "trait:common_1");
        },
        want: &["7 `common` traits; needs at least 8"],
    },
    Case {
        name: "trait aura not permanent",
        edit: |f| set(f, "auras/traits.json", 0, &["scope"], json!("run")),
        want: &["trait:common_0: aura: `aura:trait.sturdy` must have scope `permanent`"],
    },
    Case {
        name: "too few rare traits",
        edit: |f| remove_item(f, "traits.json", "trait:rare_0"),
        want: &["3 `rare` traits; needs at least 4"],
    },
    // --- boons, dungeons, packs, events (spec 06 §5.1, 13 §7.3) ---------
    Case {
        name: "boon weight 0",
        edit: |f| set(f, "boons.json", 0, &["weight"], json!(0)),
        want: &["boon:might: weight: must be > 0"],
    },
    // [ABIL-023] ADR-0033, ADR-0036: a run aura is never `Permanent`.
    Case {
        name: "boon aura is permanent",
        edit: |f| set(f, "boons.json", 0, &["aura"], json!("aura:rarity.uncommon")),
        want: &[
            "boon:might: aura: `aura:rarity.uncommon` has scope `permanent`; combat setup applies the aura of a boon, run modifier, consumable, or event outcome through the in-combat path",
        ],
    },
    Case {
        name: "boon downside is permanent",
        edit: |f| {
            set(
                f,
                "boons.json",
                1,
                &["downside"],
                json!("aura:rarity.uncommon"),
            )
        },
        want: &[
            "boon:blood_pact: downside: `aura:rarity.uncommon` has scope `permanent`; combat setup applies the aura of a boon, run modifier, consumable, or event outcome through the in-combat path",
        ],
    },
    Case {
        name: "modifier on_party is permanent",
        edit: |f| {
            set(
                f,
                "modifiers.json",
                0,
                &["on_party"],
                json!("aura:rarity.uncommon"),
            );
        },
        want: &[
            "modifier:fortified: on_party: `aura:rarity.uncommon` has scope `permanent`; combat setup applies the aura of a boon, run modifier, consumable, or event outcome through the in-combat path",
        ],
    },
    Case {
        name: "modifier on_enemies is permanent",
        edit: |f| {
            set(
                f,
                "modifiers.json",
                0,
                &["on_enemies"],
                json!("aura:rarity.uncommon"),
            );
        },
        want: &[
            "modifier:fortified: on_enemies: `aura:rarity.uncommon` has scope `permanent`; combat setup applies the aura of a boon, run modifier, consumable, or event outcome through the in-combat path",
        ],
    },
    Case {
        name: "consumable on_use_aura is permanent",
        edit: |f| {
            push_item(
                f,
                "generated/items/rfc.json",
                json!({
                    "id": "item:elixir", "name": "Elixir", "icon": "INV_Potion_43",
                    "quality": "common", "slot_kind": "trinket", "armor_type": "none",
                    "required_level": 1, "item_level": 5, "sell_price_copper": 10,
                    "buy_price_copper": 50, "max_stack": 5,
                    "on_use_aura": "aura:rarity.uncommon"
                }),
            );
        },
        want: &[
            "item:elixir: on_use_aura: `aura:rarity.uncommon` has scope `permanent`; combat setup applies the aura of a boon, run modifier, consumable, or event outcome through the in-combat path",
        ],
    },
    // [ABIL-023] ADR-0036: a consumable's aura stays on the run's list between
    // fights.
    Case {
        name: "consumable on_use_aura is combat-scoped",
        edit: |f| push_elixir(f, "item:elixir", "aura:warrior.battle_shout"),
        want: &[
            "item:elixir: on_use_aura: `aura:warrior.battle_shout` has scope `combat`; the aura of a boon, consumable, or event outcome is kept between fights, so it needs scope `run` (ADR-0033, ADR-0036, [ABIL-023])",
        ],
    },
    // [ABIL-023] ADR-0033: a boon's `aura` and `downside` both go on
    // `Run.run_auras` (`run::boons`).
    Case {
        name: "boon aura and downside are combat-scoped",
        edit: |f| {
            set(
                f,
                "boons.json",
                1,
                &["aura"],
                json!("aura:warrior.battle_shout"),
            );
            set(
                f,
                "boons.json",
                1,
                &["downside"],
                json!("aura:warrior.battle_shout"),
            );
        },
        want: &[
            "boon:blood_pact: aura: `aura:warrior.battle_shout` has scope `combat`; the aura of a boon, consumable, or event outcome is kept between fights, so it needs scope `run` (ADR-0033, ADR-0036, [ABIL-023])",
            "boon:blood_pact: downside: `aura:warrior.battle_shout` has scope `combat`; the aura of a boon, consumable, or event outcome is kept between fights, so it needs scope `run` (ADR-0033, ADR-0036, [ABIL-023])",
        ],
    },
    // [ABIL-023] ADR-0033: `party` and `run` go on `Run.run_auras`, `member` on
    // the member's list (`run::events::apply_aura`).
    Case {
        name: "event apply_aura outcome is combat-scoped, in any scope",
        edit: |f| {
            set(
                f,
                "events.json",
                0,
                &["options", "1", "outcomes", "0", "do"],
                json!([
                    { "apply_aura": { "aura": "aura:warrior.battle_shout", "scope": "party" } },
                    { "apply_aura": { "aura": "aura:warrior.battle_shout", "scope": "run" } },
                    { "apply_aura": { "aura": "aura:warrior.battle_shout", "scope": { "member": "tank" } } }
                ]),
            )
        },
        want: &[
            "event:shrine: options[1].outcomes[0].do[0].apply_aura.aura: `aura:warrior.battle_shout` has scope `combat`; the aura of a boon, consumable, or event outcome is kept between fights, so it needs scope `run` (ADR-0033, ADR-0036, [ABIL-023])",
            "event:shrine: options[1].outcomes[0].do[1].apply_aura.aura: `aura:warrior.battle_shout` has scope `combat`",
            "event:shrine: options[1].outcomes[0].do[2].apply_aura.aura: `aura:warrior.battle_shout` has scope `combat`",
        ],
    },
    // Every outcome scope goes on a run aura list (`run::events::apply_aura`).
    Case {
        name: "event apply_aura outcome is permanent, in any scope",
        edit: |f| {
            set(
                f,
                "events.json",
                0,
                &["options", "1", "outcomes", "0", "do"],
                json!([
                    { "apply_aura": { "aura": "aura:rarity.uncommon", "scope": "party" } },
                    { "apply_aura": { "aura": "aura:rarity.uncommon", "scope": "run" } },
                    { "apply_aura": { "aura": "aura:rarity.uncommon", "scope": { "member": "tank" } } }
                ]),
            )
        },
        want: &[
            "event:shrine: options[1].outcomes[0].do[0].apply_aura.aura: `aura:rarity.uncommon` has scope `permanent`; combat setup applies the aura of a boon, run modifier, consumable, or event outcome through the in-combat path",
            "event:shrine: options[1].outcomes[0].do[1].apply_aura.aura: `aura:rarity.uncommon` has scope `permanent`",
            "event:shrine: options[1].outcomes[0].do[2].apply_aura.aura: `aura:rarity.uncommon` has scope `permanent`",
        ],
    },
    Case {
        name: "dungeon with no segment",
        edit: |f| {
            set(f, DUNGEON, 0, &["segments"], json!([]));
            set(f, DUNGEON, 0, &["clear_at_node"], Value::Null);
        },
        want: &["dungeon:rfc: segments: needs at least one segment"],
    },
    Case {
        name: "hall view with a bad building, field of view and camera",
        edit: |f| {
            set(
                f,
                DUNGEON,
                0,
                &["hall_view"],
                json!({
                    "map_id": 1,
                    "wmo": "orgrimmar.m2",
                    "camera": {
                        "pos_milli": [0, 0, 20_000_000],
                        "look_at_milli": [0, 0, 20_000_500],
                        "fov_deg": 120
                    }
                }),
            )
        },
        want: &[
            "dungeon:rfc: hall_view.wmo: `orgrimmar.m2` is not a client building path ending in `.wmo`",
            "dungeon:rfc: hall_view.camera.fov_deg: 120 is outside 20..=90 degrees",
            "dungeon:rfc: hall_view.camera.pos_milli: [0, 0, 20000000] is off the map",
            "dungeon:rfc: hall_view.camera.look_at_milli: [0, 0, 20000500] is off the map",
            "dungeon:rfc: hall_view.camera: `pos_milli` and `look_at_milli` are less than a yard apart",
        ],
    },
    // [PROG-062] spec 08 §4.6; each shape rule is in loader.rs
    // `boss_loot_floor_must_be_one_equal_chance_group_of_uncommon_equipment`.
    Case {
        name: "boss loot floor that is not a one-pick pool",
        edit: |f| set(f, DUNGEON, 0, &["boss_loot_floor"], json!("loot:trogg")),
        want: &[
            "dungeon:rfc: boss_loot_floor: `loot:trogg` has `coin_copper`; a floor gives one item and no coin (spec 08 §4.6, `[PROG-062]`)",
        ],
    },
    Case {
        name: "inverted level range",
        edit: |f| set(f, DUNGEON, 0, &["level_range"], json!([3, 1])),
        want: &["dungeon:rfc: level_range: the low end exceeds the high end"],
    },
    Case {
        name: "duplicate segment ids",
        edit: |f| set(f, DUNGEON, 0, &["segments", "1", "id"], json!("entry")),
        want: &["dungeon:rfc: segments[1].id: segment id `entry` is used twice"],
    },
    Case {
        name: "event: null with an empty event table",
        edit: |f| set(f, DUNGEON, 0, &["event_table"], json!([])),
        want: &[
            "dungeon:rfc: segments[0].node.event: `event: null` draws from `event_table`, which is empty",
        ],
    },
    Case {
        name: "pack_table zone undeclared",
        edit: |f| {
            set(
                f,
                DUNGEON,
                0,
                &["pack_table", "0", "zones"],
                json!(["tunnels", "lava"]),
            )
        },
        want: &["dungeon:rfc: pack_table[0].zones: zone `lava` is not declared in `zones`"],
    },
    Case {
        name: "event_table weight 0",
        edit: |f| set(f, DUNGEON, 0, &["event_table", "0", "weight"], json!(0)),
        want: &["dungeon:rfc: event_table[0].weight: must be > 0"],
    },
    // [RUN-027]
    Case {
        name: "prelude_events weight 0",
        edit: |f| {
            set(
                f,
                DUNGEON,
                0,
                &["prelude_events"],
                json!([{ "event": "event:shrine", "weight": 0 }]),
            )
        },
        want: &["dungeon:rfc: prelude_events[0].weight: must be > 0"],
    },
    // [RUN-027]
    Case {
        name: "prelude event option costs gold",
        edit: |f| {
            set(
                f,
                DUNGEON,
                0,
                &["prelude_events"],
                json!([{ "event": "event:shrine", "weight": 1 }]),
            );
            set(
                f,
                "events.json",
                0,
                &["options", "0", "cost"],
                json!({ "gold_copper": 100 }),
            );
        },
        want: &[
            "dungeon:rfc: prelude_events[0].event: option `Pray` of `event:shrine` costs gold; run gold is 0 at the entrance (spec 06 §5.1, [RUN-027])",
        ],
    },
    // [RUN-027]
    Case {
        name: "prelude event option starts a fight",
        edit: |f| {
            set(
                f,
                DUNGEON,
                0,
                &["prelude_events"],
                json!([{ "event": "event:shrine", "weight": 1 }]),
            );
            set(
                f,
                "events.json",
                0,
                &["options", "1", "outcomes", "0", "do"],
                json!([{ "fight": { "pack": "pack:rfc.troggs" } }]),
            );
        },
        want: &[
            "dungeon:rfc: prelude_events[0].event: option `Leave` of `event:shrine` has a `fight` outcome; an entrance event starts no fight (spec 06 §5.1, [RUN-027])",
        ],
    },
    Case {
        name: "unlock_requires cycle, no root dungeon",
        edit: |f| set(f, DUNGEON, 0, &["unlock_requires"], json!(["dungeon:rfc"])),
        want: &[
            "no dungeon has an empty `unlock_requires`; nothing is unlocked at the start",
            "dungeon:rfc: unlock_requires: unlock requirements form a cycle",
        ],
    },
    Case {
        name: "summons without the pack feature",
        edit: |f| {
            with_caller(f, json!({ "summon": { "creature": "creature:trogg" } }));
            set(
                f,
                "dungeons/rfc/packs.json",
                1,
                &["opening_auras"],
                json!(["aura:creature.caller"]),
            );
        },
        want: &[
            "pack:rfc.boss: opening_auras[0]: `aura:creature.caller` summons",
            "pack:rfc.troggs: units[0].creature: `creature:trogg` can use `ability:creature.call`, which summons",
        ],
    },
    Case {
        name: "inactive unit nobody wakes",
        edit: |f| {
            set(
                f,
                "dungeons/rfc/packs.json",
                0,
                &["units", "1", "inactive_at_start"],
                json!(true),
            )
        },
        want: &["pack:rfc.troggs: units[1].inactive_at_start: no unit that starts active"],
    },
    Case {
        name: "event option with no outcome",
        edit: |f| {
            set(
                f,
                "events.json",
                0,
                &["options", "1", "outcomes"],
                json!([]),
            )
        },
        want: &["event:shrine: options[1].outcomes: an option needs at least one outcome"],
    },
    // ADR-0027: a purchase applies its `on_use_aura`, so a vendor sells
    // consumables only.
    Case {
        name: "vendor stock that is not a consumable",
        edit: |f| {
            set(
                f,
                "events.json",
                0,
                &["options", "1", "outcomes", "0", "do", "0"],
                json!({ "vendor": { "stock": ["item:rusty_sword"] } }),
            )
        },
        want: &[
            "event:shrine: options[1].outcomes[0].do[0].vendor.stock[0]: `item:rusty_sword` has no `on_use_aura`; a vendor sells consumables only (ADR-0027)",
        ],
    },
    // [ABIL-022] ADR-0036 (a): two auras of one group take each other off, so
    // neither item ever greys.
    Case {
        name: "vendor stock whose auras share a unique_group",
        edit: |f| {
            with_grouped_elixirs(f);
            set(
                f,
                "events.json",
                0,
                &["options", "1", "outcomes", "0", "do", "0"],
                json!({ "vendor": { "stock": ["item:might", "item:frailty"] } }),
            );
        },
        want: &[
            "event:shrine: options[1].outcomes[0].do[0].vendor.stock[1]: `item:frailty` and `item:might` have auras of `unique_group` `party_ap`; each purchase would take the other off, so neither ever greys (ADR-0036)",
        ],
    },
    // --- loot and items (spec 08 §4.6) ----------------------------------
    Case {
        name: "group-0 entry that never drops; coin_copper inverted",
        edit: |f| {
            set(
                f,
                "generated/loot/rfc.json",
                0,
                &["entries", "0", "chance_bp"],
                json!(0),
            );
            set(
                f,
                "generated/loot/rfc.json",
                0,
                &["coin_copper"],
                json!([5, 1]),
            );
        },
        want: &[
            "loot:trogg: entries[0].chance_bp: a group-0 entry rolls on its own chance and would never drop",
            "loot:trogg: coin_copper: min is above max",
        ],
    },
    // ADR-0019: a group's explicit chances fit one roll; a reference in a
    // group still rolls on its own chance.
    Case {
        name: "group explicit chances over 10000; grouped reference at chance 0",
        edit: |f| {
            set(
                f,
                "generated/loot/rfc.json",
                0,
                &["entries"],
                json!([
                    { "item": "item:rusty_sword", "chance_bp": 6000, "group": 1 },
                    { "item": "item:rusty_sword", "chance_bp": 5000, "group": 1 },
                ]),
            );
            set(
                f,
                "generated/loot/rfc.json",
                1,
                &["entries", "0"],
                json!({ "reference": "loot:trogg", "chance_bp": 0, "group": 1 }),
            );
        },
        want: &[
            "loot:trogg: entries: group 1's explicit chance_bp sum to 11000; a group's must be <= 10000",
            "loot:rfc.clear: entries[0].chance_bp: a reference rolls on its own chance, in any group, and would never drop",
        ],
    },
    // ADR-0019: a reference is processed `count` max times (vmangos u8).
    Case {
        name: "reference count max past 255",
        edit: |f| {
            set(
                f,
                "generated/loot/rfc.json",
                1,
                &["entries", "0", "count"],
                json!([1, 256]),
            );
        },
        want: &[
            "loot:rfc.clear: entries[0].count: a reference is processed `count` max times; max must be <= 255",
        ],
    },
    // ADR-0019: a grouped reference processes only that group of its table.
    Case {
        name: "grouped reference to a group its table lacks",
        edit: |f| {
            set(
                f,
                "generated/loot/rfc.json",
                1,
                &["entries", "0", "group"],
                json!(2),
            );
        },
        want: &["loot:rfc.clear: entries[0].group: loot:trogg has no group 2 item entries"],
    },
    Case {
        name: "loot nests past max_ref_depth",
        edit: |f| set(f, "tuning/loot.json", 0, &["max_ref_depth"], json!(0)),
        want: &["loot:rfc.clear: entries: references nest 1 deep; tuning:loot max_ref_depth is 0"],
    },
    // [PROG-052] ADR-0019: a grouped reference is no depth edge but still
    // one level of nesting (`loot::roll` checks max_ref_depth before it).
    Case {
        name: "grouped reference nests past max_ref_depth",
        edit: |f| {
            set(f, "tuning/loot.json", 0, &["max_ref_depth"], json!(0));
            set(
                f,
                "generated/loot/rfc.json",
                0,
                &["entries", "0", "group"],
                json!(1),
            );
            set(
                f,
                "generated/loot/rfc.json",
                1,
                &["entries", "0", "group"],
                json!(1),
            );
        },
        want: &["loot:rfc.clear: entries: references nest 1 deep; tuning:loot max_ref_depth is 0"],
    },
    Case {
        name: "item max_stack 0",
        edit: |f| set(f, "generated/items/rfc.json", 0, &["max_stack"], json!(0)),
        want: &["item:rusty_sword: max_stack: must be >= 1"],
    },
    // --- ability books ([PROG-072], issue #68) ---------------------------
    Case {
        name: "book worn, used, zero steps",
        edit: |f| {
            push_item(
                f,
                "generated/items/rfc.json",
                json!({
                    "id": "item:bad_book", "name": "Bad Book", "icon": "INV_Misc_Book_09",
                    "quality": "rare", "slot_kind": "trinket", "armor_type": "cloth",
                    "max_stack": 20, "ability_book": 0, "on_use_aura": "aura:boon.might"
                }),
            )
        },
        want: &[
            "item:bad_book: ability_book: must be >= 1 [PROG-072]",
            "item:bad_book: ability_book: a book has no on_equip_aura or on_use_aura [PROG-072]",
            "item:bad_book: ability_book: a book is not worn: armor_type `none`, no weapon_type [PROG-072]",
        ],
    },
    Case {
        name: "book drop with no book",
        edit: |f| set(f, "tuning/loot.json", 0, &["book_drop_bp"], json!(10_001)),
        want: &[
            "tuning:loot: book_drop_bp: book_drop_bp is 10001 but the pack has 0 items with ability_book; needs exactly 1 [PROG-072]",
            "tuning:loot: book_drop_bp: must be <= 10000",
        ],
    },
    Case {
        name: "item rank cost shrinks",
        edit: |f| {
            set(
                f,
                "tuning/loot.json",
                0,
                &["item_rank"],
                json!({ "first_rank_copies": 20, "copies_growth_bp": 9999, "stat_bonus_bp_per_rank": 2500 }),
            )
        },
        want: &[
            "tuning:loot: item_rank: copies_growth_bp is 9999; must be >= 10000 when ranks are on [PROG-074]",
        ],
    },
    Case {
        name: "equipment stacks",
        edit: |f| set(f, "generated/items/rfc.json", 0, &["max_stack"], json!(2)),
        want: &["item:rusty_sword: max_stack: equipment does not stack"],
    },
    // --- tuning:abilities ([ABIL-066], issue #68) ------------------------
    Case {
        name: "ability tuning sanity",
        edit: |f| {
            set(f, ABILITY_TUNING, 0, &["start_count"], json!(0));
            set(f, ABILITY_TUNING, 0, &["learn_levels"], json!([3, 2]));
            set(
                f,
                ABILITY_TUNING,
                0,
                &["quality_weights_bp", "common"],
                json!(6001),
            );
            set(
                f,
                ABILITY_TUNING,
                0,
                &["quality_power_bp", "uncommon"],
                json!(9000),
            );
        },
        want: &[
            "tuning:abilities: start_count: must be >= 1 [ABIL-066]",
            "tuning:abilities: learn_levels: must be strictly ascending [ABIL-066]",
            "tuning:abilities: ability_max: must equal start_count + learn_levels count (2) [ABIL-066]",
            "tuning:abilities: quality_weights_bp: must sum to 10000; sums to 10001 [ABIL-066]",
            "tuning:abilities: quality_power_bp: every value must be >= 10000 and non-decreasing",
        ],
    },
    Case {
        // The valid pack's `level_cap` is 3.
        name: "learn level past the level cap",
        edit: |f| set(f, ABILITY_TUNING, 0, &["learn_levels"], json!([2, 4])),
        want: &[
            "tuning:abilities: learn_levels: every level must be <= tuning:progression level_cap (3) [ABIL-066]",
        ],
    },
    // --- policies ([SIM-041]) -------------------------------------------
    Case {
        name: "choice kind with no default policy",
        edit: |f| remove_item(f, "policy_defaults.json", "policy:talent_pick"),
        want: &["no default policy for choice kind TalentPick [SIM-041]"],
    },
    Case {
        name: "policy prefer that never fits its kind",
        // Item 1 is policy:event_decision: no event option is a Decline.
        edit: |f| {
            set(
                f,
                "policy_defaults.json",
                1,
                &["rules", "0", "prefer"],
                json!("decline"),
            )
        },
        want: &[
            "policy:event_decision: rules[0].prefer: prefer Decline never picks an option of this choice kind [SIM-040]",
        ],
    },
    Case {
        name: "policy bp threshold above 10000",
        edit: |f| {
            set(
                f,
                "policy_defaults.json",
                0,
                &["rules", "0", "when"],
                json!({ "party_avg_hp_below_bp": 10_001 }),
            );
            set(
                f,
                "policy_defaults.json",
                1,
                &["rules", "0", "unless"],
                json!({ "option_requires_gold_above_bp_of_balance": 20_000 }),
            );
        },
        want: &[
            "policy:boon_pick: rules[0].when.party_avg_hp_below_bp: 10001 bp is above 10000 [SIM-040]",
            "policy:event_decision: rules[0].unless.option_requires_gold_above_bp_of_balance: 20000 bp is above 10000 [SIM-040]",
        ],
    },
    // --- tuning tables (specs 04 §4.1, 07 §5.1, 08 §4.6, 12 [TEST-043]) --
    Case {
        name: "combat tuning bounds",
        edit: |f| {
            set(f, COMBAT, 0, &["crit_mult_bp", "heal"], json!(9_999));
            set(f, COMBAT, 0, &["armor_k_base"], json!(0));
            set(f, COMBAT, 0, &["atb_base_fill"], json!(0));
            set(f, COMBAT, 0, &["atb_speed_min_bp"], json!(0));
            set(f, COMBAT, 0, &["combat_max_ticks"], json!(0));
            set(f, COMBAT, 0, &["prepare_max_ticks"], json!(0));
        },
        want: &[
            "tuning:combat: crit_mult_bp: every crit multiplier must be >= 10000",
            "tuning:combat: armor_k_base: must be > 0",
            "tuning:combat: atb_base_fill: must be > 0",
            "tuning:combat: atb_speed_min_bp: must be >= 1",
            "tuning:combat: combat_max_ticks: must be > 0",
            "tuning:combat: prepare_max_ticks: must be > 0",
        ],
    },
    Case {
        name: "a fight's length cap reaches the run's bound",
        edit: |f| set(f, COMBAT, 0, &["combat_max_ticks"], json!(36_000)),
        want: &[
            "tuning:combat: combat_max_ticks: 36000 must be below tuning:run max_run_ticks (36000)",
        ],
    },
    Case {
        name: "atb speed bounds out of order",
        edit: |f| set(f, COMBAT, 0, &["atb_speed_max_bp"], json!(2_000)),
        want: &["tuning:combat: atb_speed_max_bp: must be >= atb_speed_min_bp"],
    },
    Case {
        name: "xp_to_next too short",
        edit: |f| set(f, PROGRESSION, 0, &["xp_to_next"], json!([400, 900])),
        want: &["tuning:progression: xp_to_next: 2 entries; needs at least level_cap (3)"],
    },
    Case {
        name: "progression tuning order and range",
        edit: |f| {
            set(f, PROGRESSION, 0, &["xp_to_next"], json!([400, 400, 1400]));
            set(f, PROGRESSION, 0, &["talent_tiers"], json!([2, 61]));
        },
        want: &[
            "tuning:progression: xp_to_next: must be strictly increasing",
            "tuning:progression: talent_tiers: every tier level must be <= 60",
        ],
    },
    Case {
        name: "guild tuning bounds",
        edit: |f| {
            set(f, GUILD, 0, &["guild_xp_curve"], json!([100, 200]));
            set(f, GUILD, 0, &["rarity_weights_bp", "common"], json!(6_001));
            set(f, GUILD, 0, &["roster_cap_base"], json!(4));
            set(f, GUILD, 0, &["name_rules"], json!({ "min": 0, "max": 12 }));
            set(f, GUILD, 0, &["starter_trait_slate"], json!(0));
        },
        want: &[
            "tuning:guild: guild_xp_curve: must start at 0, have >= 2 entries, and strictly increase",
            "tuning:guild: rarity_weights_bp: must sum to 10000",
            "tuning:guild: roster_cap_base: must be >= 5",
            "tuning:guild: name_rules: must have 1 <= min <= max",
            "tuning:guild: starter_trait_slate: must be >= 1",
        ],
    },
    // [CONTENT-035] the mission board tuning (spec 07 §5.1, issue #61).
    Case {
        name: "mission tuning bounds",
        edit: |f| {
            set(f, GUILD, 0, &["missions", "board_size"], json!(0));
            set(
                f,
                GUILD,
                0,
                &["missions", "board_refresh_ticks"],
                json!(599),
            );
            set(f, GUILD, 0, &["missions", "fail_bp_min"], json!(10_001));
        },
        want: &[
            "tuning:guild: missions.board_size: must be >= 1",
            "tuning:guild: missions.board_refresh_ticks: must be >= 600",
            "tuning:guild: missions.fail_bp_min: must be <= 10000",
        ],
    },
    // [CONTENT-035] every per-mission invariant (spec 07 §5.1, issue #61).
    Case {
        name: "mission bounds",
        edit: |f| {
            push_item(
                f,
                "missions.json",
                json!({
                    "id": "mission:bad", "name": "Bad", "icon": "INV_Misc_Note_01",
                    "category": "treasure", "description": "Bad.",
                    "min_level": 1, "min_heroes": 2, "max_heroes": 1,
                    "duration_ticks": 599, "fail_bp": 9000, "crit_bp": 1001,
                    "board_weight": 0,
                    "rewards": {
                        "copper_per_level": [5, 1],
                        "gear": { "armor_types": ["plate"], "count": 0 }
                    }
                }),
            )
        },
        want: &[
            "mission:bad: max_heroes: must have 1 <= min_heroes <= max_heroes <= 3",
            "mission:bad: duration_ticks: must be in 600..=36000",
            "mission:bad: crit_bp: fail_bp + crit_bp must be <= 10000",
            "mission:bad: board_weight: must be > 0",
            "mission:bad: rewards.copper_per_level: must have lo <= hi",
            "mission:bad: rewards.gear.count: must be >= 1",
            "mission:bad: rewards.gear.armor_types: no `random_gear` item has one of these armor types",
        ],
    },
    // [CONTENT-035] a mission that pays nothing, and a board a new guild cannot fill.
    Case {
        name: "mission with no reward above the starting level",
        edit: |f| {
            set(f, "missions.json", 0, &["min_level"], json!(14));
            set(f, "missions.json", 0, &["rewards"], json!({}));
        },
        want: &[
            "mission:bounty_board: rewards: must give XP, gold, loot, gear or a recruit",
            "no mission has min_level <= tuning:guild starting_level (13)",
        ],
    },
    // [GUILD-049] more always-offered missions than one board holds.
    Case {
        name: "too many board_always missions",
        edit: |f| {
            set(f, GUILD, 0, &["missions", "board_size"], json!(1));
            set(f, "missions.json", 0, &["board_always"], json!(true));
            push_item(
                f,
                "missions.json",
                json!({
                    "id": "mission:recruit", "name": "Recruit", "icon": "INV_Misc_Note_01",
                    "category": "recruit", "description": "Recruit.",
                    "min_level": 1, "min_heroes": 1, "max_heroes": 1,
                    "duration_ticks": 6000, "fail_bp": 1000, "crit_bp": 0,
                    "board_always": true, "rewards": { "recruit": true }
                }),
            );
        },
        want: &[
            "mission:recruit: board_always: more than tuning:guild missions.board_size (1) missions have board_always",
        ],
    },
    Case {
        name: "rarity aura missing or wrong",
        edit: |f| {
            remove_item(f, "auras/rarity.json", "aura:rarity.epic");
            set(
                f,
                "auras/rarity.json",
                0,
                &["modifiers", "0", "stat_mult", "bp"],
                json!(500),
            );
        },
        want: &[
            "tuning:guild: rarity_stat_mult_bp.epic: needs the permanent aura `aura:rarity.epic`",
            "aura:rarity.uncommon: modifiers: a rarity aura is permanent and holds only `stat_mult` modifiers of 400 bp",
        ],
    },
    Case {
        name: "gear presets",
        edit: |f| {
            push_item(
                f,
                "generated/items/rfc.json",
                json!({
                    "id": "item:elixir", "name": "Elixir", "icon": "INV_Potion_43",
                    "quality": "common", "slot_kind": "trinket", "armor_type": "none",
                    "required_level": 1, "item_level": 5, "sell_price_copper": 10,
                    "buy_price_copper": 50, "max_stack": 5,
                    "on_use_aura": "aura:boon.might"
                }),
            );
            set(
                f,
                "tuning/gear_presets.json",
                0,
                &["sets"],
                json!({ "geared": { "starter_kit": false,
                "items": ["item:rusty_sword", "item:elixir", "item:rusty_sword"] } }),
            );
        },
        want: &[
            "tuning:gear_presets: sets: must define `starter`",
            "tuning:gear_presets: sets.geared.items[1]: `item:elixir` is a consumable, not equipment",
            "tuning:gear_presets: sets.geared.items[2]: `item:rusty_sword` is listed twice",
        ],
    },
    // --- other conditions of sites shared by several checks -------------
    Case {
        name: "on_hp_below_bp at 0",
        edit: |f| {
            set(
                f,
                "auras/classes.json",
                0,
                &["triggers"],
                json!([
                    { "on": { "on_hp_below_bp": { "bp": 0 } }, "effects": ["taunt"] }
                ]),
            )
        },
        want: &["aura:warrior.shield_block: triggers[0].on.on_hp_below_bp.bp: must be in 1..10000"],
    },
    Case {
        name: "melee crit multiplier below 1x",
        edit: |f| set(f, COMBAT, 0, &["crit_mult_bp", "melee"], json!(9_999)),
        want: &["tuning:combat: crit_mult_bp: every crit multiplier must be >= 10000"],
    },
    Case {
        name: "guild_xp_curve too short",
        edit: |f| set(f, GUILD, 0, &["guild_xp_curve"], json!([0])),
        want: &["tuning:guild: guild_xp_curve: must start at 0, have >= 2 entries"],
    },
    Case {
        name: "guild_xp_curve not increasing",
        edit: |f| set(f, GUILD, 0, &["guild_xp_curve"], json!([0, 100, 100])),
        want: &["tuning:guild: guild_xp_curve: must start at 0, have >= 2 entries"],
    },
    Case {
        name: "name rules min above max",
        edit: |f| {
            set(
                f,
                GUILD,
                0,
                &["name_rules"],
                json!({ "min": 13, "max": 12 }),
            );
            set(
                f,
                GUILD,
                0,
                &["guild_name_rules"],
                json!({ "min": 0, "max": 24 }),
            );
        },
        want: &[
            "tuning:guild: name_rules: must have 1 <= min <= max",
            "tuning:guild: guild_name_rules: must have 1 <= min <= max",
        ],
    },
    // [GUILD-002] ADR-0023: every default "<Name>'s Company" must fit
    // guild_name_rules, so it can be typed back (review of task 1.6.6).
    Case {
        name: "default guild name too long for guild_name_rules",
        edit: |f| set(f, GUILD, 0, &["name_rules"], json!({ "min": 2, "max": 15 })),
        want: &[
            "tuning:guild: guild_name_rules: must admit every default \"<Name>'s Company\" (min <= name_rules.min + 10, name_rules.max + 10 <= max)",
        ],
    },
    Case {
        name: "default guild name too short for guild_name_rules",
        edit: |f| {
            set(
                f,
                GUILD,
                0,
                &["guild_name_rules"],
                json!({ "min": 13, "max": 24 }),
            )
        },
        want: &[
            "tuning:guild: guild_name_rules: must admit every default \"<Name>'s Company\" (min <= name_rules.min + 10, name_rules.max + 10 <= max)",
        ],
    },
];

// --- loader (load.rs) coverage, task 1.1.11 ------------------------------

/// Every diagnostic of loading `dirs` from disk (`load_dirs`).
fn dir_diagnostics(dirs: &[&Path]) -> Vec<ContentError> {
    match crate::load::load_dirs(dirs) {
        Ok(db) => db.warnings().to_vec(),
        Err(list) => list,
    }
}

fn put(files: &mut Files, path: &str, bytes: &str) {
    files.insert(path.to_owned(), bytes.as_bytes().to_vec());
}

/// One failing edit per `load.rs` diagnostic (spec 09 §5, §9,
/// `[CONTENT-001]`–`[CONTENT-003]`, `[CONTENT-020]`). The file-system
/// diagnostics (`read_tree`) are reached by `every_loader_site_is_reached`.
const LOAD_CASES: &[Case] = &[
    // --- the `{ kind, items }` envelope ---------------------------------
    Case {
        name: "invalid JSON",
        edit: |f| put(f, "bad.json", "{ \"kind\": "),
        want: &["error: valid/bad.json: invalid JSON:"],
    },
    Case {
        name: "file not an object",
        edit: |f| put(f, "bad.json", "[]"),
        want: &["error: valid/bad.json: a content file is an object `{ kind, items }`"],
    },
    Case {
        name: "kind not a string",
        edit: |f| put(f, "bad.json", r#"{ "kind": 1, "items": [] }"#),
        want: &["error: valid/bad.json: kind: `kind` must be a string"],
    },
    Case {
        name: "missing kind",
        edit: |f| put(f, "bad.json", r#"{ "items": [] }"#),
        want: &["error: valid/bad.json: missing `kind`"],
    },
    Case {
        name: "items not an array",
        edit: |f| put(f, "bad.json", r#"{ "kind": "boon", "items": {} }"#),
        want: &["error: valid/bad.json: items: `items` must be an array"],
    },
    Case {
        name: "missing items",
        edit: |f| put(f, "bad.json", r#"{ "kind": "boon" }"#),
        want: &["error: valid/bad.json: missing `items`"],
    },
    Case {
        name: "unknown top-level field",
        edit: |f| put(f, "bad.json", r#"{ "kind": "boon", "items": [], "x": 1 }"#),
        want: &[
            "error: valid/bad.json: x: unknown top-level field `x`; expected `kind` and `items`",
        ],
    },
    Case {
        name: "unknown kind",
        edit: |f| put(f, "bad.json", r#"{ "kind": "widget", "items": [] }"#),
        want: &["error: valid/bad.json: kind: unknown content kind `widget`"],
    },
    Case {
        name: "item does not parse",
        edit: |f| set(f, "boons.json", 0, &["name"], json!(7)),
        want: &["error: valid/boons.json: boon:"],
    },
    // --- the manifest ---------------------------------------------------
    Case {
        name: "no pack.json",
        edit: |f| {
            f.remove("pack.json");
        },
        want: &["error: valid/pack.json: pack has no pack.json"],
    },
    Case {
        name: "pack.json does not parse",
        edit: |f| put(f, "pack.json", r#"{ "id": "valid" }"#),
        want: &["error: valid/pack.json: missing field `version`"],
    },
    Case {
        name: "pack.json is not JSON",
        edit: |f| put(f, "pack.json", "{"),
        want: &["error: valid/pack.json: EOF while parsing an object"],
    },
    Case {
        name: "pack needs a newer sim",
        edit: |f| {
            edit(f, "pack.json", |v| v["min_sim_version"] = json!(99));
        },
        want: &[
            "error: valid/pack.json: min_sim_version: pack needs sim version 99, this build is 1",
        ],
    },
    // --- one definition per id ([CONTENT-002]) ----------------------------
    Case {
        name: "defined twice",
        edit: |f| {
            let boons = f["boons.json"].clone();
            f.insert("boons_again.json".to_owned(), boons);
        },
        want: &["defined more than once: valid/boons.json, valid/boons_again.json"],
    },
    Case {
        name: "two overrides",
        edit: |f| {
            let over = f["overrides/creatures.json"].clone();
            f.insert("overrides/creatures_again.json".to_owned(), over);
        },
        want: &["defined in more than one overrides/ file:"],
    },
    Case {
        name: "override of an authored definition",
        edit: |f| {
            let boons = f["boons.json"].clone();
            f.insert("overrides/boons.json".to_owned(), boons);
        },
        want: &[
            "overrides/ may only replace a generated/ definition; also defined in valid/boons.json",
        ],
    },
    Case {
        name: "spec in two classes",
        edit: |f| {
            let warrior = f[WARRIOR].clone();
            f.insert("classes/warrior_again.json".to_owned(), warrior);
            edit(f, "classes/warrior_again.json", |v| {
                v["items"][0]["id"] = json!("class:warrior_again");
            });
        },
        want: &["is also defined by class:"],
    },
    // --- tuning ([CONTENT-001], spec 09 §9) -------------------------------
    Case {
        name: "missing tuning table",
        edit: |f| {
            f.remove("tuning/save.json");
        },
        want: &["error: valid/tuning/save.json: tuning:save: missing tuning table"],
    },
];

// [CONTENT-020] [ARCH-011] every loader diagnostic has a failing case.
// Unix only: the "cannot read file" case is a committed dangling symlink.
#[cfg(unix)]
#[test]
fn every_loader_site_is_reached() {
    let valid = read_pack("valid");
    let mut hit = BTreeSet::new();
    for case in LOAD_CASES {
        let mut files = valid.clone();
        (case.edit)(&mut files);
        hit.extend(reached_in(&diagnostics(&[("valid", &files)]), "load.rs"));
    }
    let packs = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/packs");
    let fs_cases: [(&Path, &str); 2] = [
        (&packs.join("no_such_pack"), "cannot read directory:"),
        (
            &packs.join("unreadable"),
            "unreadable/dangling.json: cannot read file:",
        ),
    ];
    for (dir, want) in fs_cases {
        let list = dir_diagnostics(&[dir]);
        assert!(
            list.iter()
                .any(|e| e.site.0.ends_with("load.rs") && e.to_string().contains(want)),
            "{}: no `{want}` in {list:#?}",
            dir.display()
        );
        hit.extend(reached_in(&list, "load.rs"));
    }
    assert_covered("load.rs", LOAD_RS, &load_sites_in(LOAD_RS), &hit);
}

// [CONTENT-020] each loader case reports its error(s), raised by the loader.
#[test]
fn each_loader_case_reports_its_errors() {
    let valid = read_pack("valid");
    let mut failed = Vec::new();
    for case in LOAD_CASES {
        let mut files = valid.clone();
        (case.edit)(&mut files);
        let list = diagnostics(&[("valid", &files)]);
        let lines: Vec<String> = list.iter().map(ToString::to_string).collect();
        for want in case.want {
            let hit = list
                .iter()
                .zip(&lines)
                .any(|(e, l)| e.site.0.ends_with("load.rs") && l.contains(want));
            if !hit {
                failed.push(format!("{}: no `{want}` in {lines:#?}", case.name));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

// [ARCH-011] the load.rs scan lists `diags.push(`, `.push(Severity` (any
// receiver) and `file_err(` calls, but not the helper's own body or comments.
#[test]
fn load_site_scan_skips_the_helper() {
    let src = "fn parse() {
    // diags.push(a comment is not a site);
    diags.push(Severity::Error, f, None, None, \"a\");
    return file_err(diags, f, None, \"b\".into());
    d.push(Severity::Error, f, None, None, \"another receiver\");
}

#[cfg_attr(test, track_caller)]
fn file_err(diags: &mut Diagnostics, f: &str, field: Option<&str>, msg: String) {
    diags.push(Severity::Error, f, None, None, msg);
}
fn after() {
    file_err(diags, f, None, \"c\".into());
}
";
    assert_eq!(
        load_sites_in(src).into_iter().collect::<Vec<_>>(),
        vec![3, 4, 5, 13]
    );
}
