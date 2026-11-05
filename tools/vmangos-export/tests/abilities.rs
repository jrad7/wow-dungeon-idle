//! Abilities against the client's spells: spec 09 §6, `[ABIL-033]`, ADR-0047.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Result;
use idle_content::tuning::CreatureConversion;
use vmangos_export::abilities::{
    AbilitiesChecked, NO_SPELL, check_ability_visuals, coverage_problems, read_abilities,
};
use vmangos_export::creature_stats::read_conversion;
use vmangos_export::dump::Dump;
use vmangos_export::inputs::{AbilitySpells, Inputs};
use vmangos_export::report::Report;
use vmangos_export::source::{PatchFilter, TableSpec};

const SPELLS_ONLY: &[TableSpec] = &[TableSpec {
    name: "spell_template",
    filter: PatchFilter::HighestBuild { key: "entry" },
}];

/// Spell 7 changes its visual at 5086 and again after 1.12.1; spell 8 has none.
fn dump() -> Dump {
    Dump::parse(
        "CREATE TABLE `spell_template` (\n  `entry` int,\n  `build` int,\n  `spellVisual1` int\n) x;\n\
         INSERT INTO `spell_template` VALUES (7,4222,1),(7,6005,99),(7,5086,28),(8,4222,0);\n",
        SPELLS_ONLY,
    )
    .unwrap()
}

fn spells(rows: &str) -> AbilitySpells {
    let spells: AbilitySpells =
        serde_json::from_str(&format!(r#"{{ "by_ability": {{ {rows} }} }}"#)).unwrap();
    spells.checked().unwrap()
}

/// `check_ability_visuals` on a pack holding these abilities, one folder down as the real ones are.
fn check(test: &str, visuals: &[(&str, &str)], rows: &str) -> Result<(AbilitiesChecked, Report)> {
    let pack = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("abilities_{test}"));
    let _ = fs::remove_dir_all(&pack);
    fs::create_dir_all(pack.join("abilities/creatures")).unwrap();
    let items: Vec<String> = visuals
        .iter()
        .map(|(id, visual)| {
            format!(
                r#"{{ "id": "ability:{id}", "name": "X", "icon": "X", "school": "fire",
                "targeting": {{ "single": {{ "side": "enemies" }} }}, "effects": [], "visual": {visual} }}"#
            )
        })
        .collect();
    let text = format!(r#"{{ "kind": "ability", "items": [{}] }}"#, items.join(","));
    fs::write(pack.join("abilities/creatures/x.json"), text).unwrap();
    fs::write(pack.join("abilities/README.txt"), "not an ability file").unwrap();
    let mut report = Report::default();
    let checked = check_ability_visuals(&dump(), &spells(rows), &pack, &mut report)?;
    Ok((checked, report))
}

fn error(result: Result<(AbilitiesChecked, Report)>) -> String {
    format!("{:#}", result.unwrap_err())
}

// Spec 09 §6: the row with the highest build at or below 5875 decides.
#[test]
fn an_ability_shows_its_spells_visual_at_the_clients_build() {
    let (checked, report) = check(
        "good",
        &[
            ("a.seven", r#"{ "spell_visual": 28 }"#),
            ("a.eight", "{}"),
            ("a.none", "{}"),
        ],
        r#""ability:a.seven": { "spell": 7 }, "ability:a.eight": { "spell": 8 },
           "ability:a.none": { "notes": "invented" }"#,
    )
    .unwrap();
    assert_eq!(
        checked,
        AbilitiesChecked {
            with_spell: 2,
            without: 1
        }
    );
    assert_eq!(report.lines(NO_SPELL), ["ability:a.none: invented"]);
}

// Spec 09 §6: priest.renew's 3238 was this mistake: a number no spell of its name has.
#[test]
fn a_visual_that_is_not_the_spells_is_an_error() {
    for (test, visual) in [
        ("older_build", r#"{ "spell_visual": 1 }"#),
        ("later_build", r#"{ "spell_visual": 99 }"#),
        ("missing", "{}"),
    ] {
        let found = visual
            .split_whitespace()
            .nth(2)
            .map_or("0".to_owned(), str::to_owned);
        let wrong = error(check(
            test,
            &[("a.x", visual)],
            r#""ability:a.x": { "spell": 7 }"#,
        ));
        assert!(
            wrong.contains(&format!(
                "ability:a.x: spell 7 has spellVisual1 28, not {found}"
            )),
            "{wrong}"
        );
    }
}

#[test]
fn a_spell_the_dump_does_not_have_is_an_error() {
    let wrong = error(check(
        "no_spell",
        &[("a.x", "{}")],
        r#""ability:a.x": { "spell": 9 }"#,
    ));
    assert!(wrong.contains("ability:a.x: spell 9 has no row"), "{wrong}");
}

// An ability with no row, and a row with no ability, would each only look finished.
#[test]
fn every_ability_needs_a_row_and_every_row_an_ability() {
    let wrong = error(check(
        "stale",
        &[("a.x", "{}")],
        r#""ability:a.y": { "notes": "gone" }"#,
    ));
    assert!(wrong.contains("ability:a.x has no row"), "{wrong}");
    assert!(
        wrong.contains("ability:a.y is not an ability in the pack"),
        "{wrong}"
    );
}

#[test]
fn an_ability_that_is_no_spell_shows_no_visual() {
    let wrong = error(check(
        "shows",
        &[("a.x", r#"{ "spell_visual": 28 }"#)],
        r#""ability:a.x": { "notes": "invented" }"#,
    ));
    assert!(
        wrong.contains("names no spell but has spell_visual 28"),
        "{wrong}"
    );
}

// A row is a spell or a reason: with neither, nothing says why it is bare.
#[test]
fn a_row_needs_a_spell_or_a_reason() {
    let parse = |row: &str| -> Result<AbilitySpells> {
        let text = format!(r#"{{ "by_ability": {{ "ability:a.x": {row} }} }}"#);
        serde_json::from_str::<AbilitySpells>(&text)?.checked()
    };
    assert!(parse(r#"{ "spell": 7 }"#).is_ok());
    assert!(parse(r#"{ "spell": 7, "notes": "a look-alike" }"#).is_ok());
    assert!(parse(r#"{ "notes": "invented" }"#).is_ok());
    for bad in ["{}", r#"{ "notes": "  " }"#] {
        let wrong = format!("{:#}", parse(bad).unwrap_err());
        assert!(
            wrong.contains("ability:a.x has no spell and no reason"),
            "{wrong}"
        );
    }
    assert!(
        parse(r#"{ "spell": 7, "effect": 1 }"#).is_err(),
        "no such field"
    );
    let not_an_ability = r#"{ "by_ability": { "creature:x": { "spell": 7 } } }"#;
    assert!(serde_json::from_str::<AbilitySpells>(not_an_ability).is_err());
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// [ABIL-033] The real files, with no dump, so `just check` sees a new ability with no row.
#[test]
fn the_shipped_abilities_all_have_a_row() {
    let pack = root().join("content/base");
    let conversion: CreatureConversion = read_conversion(&pack).unwrap();
    let inputs = Inputs::read(&root().join("tools/vmangos-export"), conversion).unwrap();
    let abilities = read_abilities(&pack).unwrap();
    assert!(abilities.len() > 100, "found {}", abilities.len());
    assert_eq!(
        coverage_problems(&abilities, &inputs.ability_spells),
        Vec::<String>::new()
    );
}
