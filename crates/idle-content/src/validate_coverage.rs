//! Validator branch coverage (task 1.1.8, from the review of 1.1.2): every
//! diagnostic call site in `validate.rs` (`err`/`warn`/`err_file`/`push` with
//! any receiver, `d.push`) must be reached by at least one case below. Sites are listed by scanning the
//! source; reached sites are read from the `site` each diagnostic records
//! (`#[track_caller]`, test builds only).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Value, json};

use crate::error::ContentError;
use crate::load::{PackSource, load_layers};

type Files = BTreeMap<String, Vec<u8>>;

const VALIDATE_RS: &str = include_str!("validate.rs");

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
    const HELPERS: [&str; 4] = ["fn push(", "fn err(", "fn warn(", "fn err_file("];
    const CALLS: [&str; 5] = [
        ".err(",
        ".warn(",
        ".err_file(",
        ".push(Severity",
        ".d.push(",
    ];
    let mut out = BTreeSet::new();
    let mut in_helper = false;
    for (l, n) in src.lines().zip(1..) {
        let t = l.trim_start();
        if HELPERS.iter().any(|h| t.starts_with(h)) {
            in_helper = true;
        } else if in_helper && l == "    }" {
            in_helper = false;
        } else if !in_helper
            && !t.starts_with("//")
            && (t.starts_with("d.push(") || CALLS.iter().any(|c| l.contains(c)))
        {
            out.insert(n);
        }
    }
    out
}

fn reached(list: &[ContentError]) -> impl Iterator<Item = u32> + '_ {
    list.iter()
        .filter(|e| e.site.0.ends_with("validate.rs"))
        .map(|e| e.site.1)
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
    let sites = sites();
    // A diagnostic raised from a line the scan does not list (a helper
    // without `#[track_caller]`, or a new way of reporting) would make the
    // listing incomplete.
    let unlisted: Vec<&u32> = hit.difference(&sites).collect();
    assert!(
        unlisted.is_empty(),
        "validate.rs lines raised diagnostics but are not listed as sites: {unlisted:?}"
    );
    let missing: Vec<String> = sites
        .difference(&hit)
        .map(|n| {
            format!(
                "validate.rs:{n}: {}",
                VALIDATE_RS.lines().nth(*n as usize - 1).unwrap().trim()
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
const DUNGEON: &str = "dungeons/rfc/dungeon.json";
const COMBAT: &str = "tuning/combat.json";
const PROGRESSION: &str = "tuning/progression.json";
const GUILD: &str = "tuning/guild.json";

/// One failing edit per validator rule that `broken/` and `warn/` do not
/// reach (spec 09 §13, 05 §7.1, 06 §5.1, 07 §5.1, 08 §4.6, 13 §7.3).
const CASES: &[Case] = &[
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
        name: "kit ability unlocks too late",
        edit: |f| set(f, WARRIOR_ABILITIES, 1, &["unlock_level"], json!(26)),
        want: &[
            "spec:warrior.protection: kit[0]: `ability:warrior.heroic_strike` unlocks at level 26; kit abilities unlock by 25",
        ],
    },
    Case {
        name: "tank taunt unlocks too late",
        edit: |f| set(f, WARRIOR_ABILITIES, 2, &["unlock_level"], json!(7)),
        want: &[
            "spec:warrior.protection: kit: a tank kit needs exactly one taunt ability unlocked by level 6; has 1",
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
    // --- abilities and effects (spec 05 §7.1) ---------------------------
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
    Case {
        name: "dungeon with no segment",
        edit: |f| {
            set(f, DUNGEON, 0, &["segments"], json!([]));
            set(f, DUNGEON, 0, &["clear_at_node"], Value::Null);
        },
        want: &["dungeon:rfc: segments: needs at least one segment"],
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
    Case {
        name: "loot nests past max_ref_depth",
        edit: |f| set(f, "tuning/loot.json", 0, &["max_ref_depth"], json!(0)),
        want: &["loot:rfc.clear: entries: references nest 1 deep; tuning:loot max_ref_depth is 0"],
    },
    Case {
        name: "item max_stack 0",
        edit: |f| set(f, "generated/items/rfc.json", 0, &["max_stack"], json!(0)),
        want: &["item:rusty_sword: max_stack: must be >= 1"],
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
        },
        want: &[
            "tuning:combat: crit_mult_bp: every crit multiplier must be >= 10000",
            "tuning:combat: armor_k_base: must be > 0",
            "tuning:combat: atb_base_fill: must be > 0",
            "tuning:combat: atb_speed_min_bp: must be >= 1",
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
            set(f, GUILD, 0, &["role_fill_weights_bp", "dps"], json!(6_501));
            set(f, GUILD, 0, &["roster_cap_base"], json!(4));
            set(f, GUILD, 0, &["name_rules"], json!({ "min": 0, "max": 12 }));
            set(f, GUILD, 0, &["starter_trait_slate"], json!(0));
        },
        want: &[
            "tuning:guild: guild_xp_curve: must start at 0, have >= 2 entries, and strictly increase",
            "tuning:guild: rarity_weights_bp: must sum to 10000",
            "tuning:guild: role_fill_weights_bp: must sum to 10000",
            "tuning:guild: roster_cap_base: must be >= 5",
            "tuning:guild: name_rules: must have 1 <= min <= max",
            "tuning:guild: starter_trait_slate: must be >= 1",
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
                    "on_use_aura": "aura:warrior.battle_shout"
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
];
