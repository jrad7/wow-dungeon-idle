//! `idle-headless ability` and `aura`: a definition's resolved numbers on a
//! synthetic unit ([ABIL-051], spec 01 §4.6), over `content/base`. The expected
//! numbers are worked by hand from the spec 04 §3.5 formula, not by the code.

use std::path::Path;
use std::process::{Command, Output};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_idle-headless"))
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args(args)
        .output()
        .unwrap()
}

fn stdout(args: &[&str]) -> String {
    let out = cli(args);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {text}\n{err}");
    text
}

// [ABIL-051] `ability:creature.strike` is 130% AP physical melee. The trogg as
// both ends: AP 164 (RFC's creature scale since task 5.2.4: damage 25000 bp, health
// 15000 bp) so raw 213; variance ±10% gives 191, 213, 234; K = 400 + 85 * 13 = 1505
// against armor 653 keeps 1505/2158; a crit doubles before armor.
#[test]
fn ability_prints_resolved_numbers_against_the_creature() {
    let text = stdout(&[
        "ability",
        "ability:creature.strike",
        "--vs",
        "creature:ragefire_trogg",
    ]);
    assert!(
        text.contains("damage (Physical, Melee): 133..163 (mid 148), crit 266..326 at 0 bp"),
        "{text}"
    );
    assert!(text.contains("target creature:ragefire_trogg level 13: health 1476,"));
}

// [ABIL-051] A class ability takes its caster from the id, or `--class`, and the
// caster's stats move the numbers.
#[test]
fn ability_takes_its_caster_from_the_id_or_the_flag() {
    let vs = "creature:ragefire_trogg";
    let warrior = stdout(&["ability", "ability:warrior.heroic_strike", "--vs", vs]);
    assert!(
        warrior.contains("caster class:warrior level 13:"),
        "{warrior}"
    );
    let mage = stdout(&[
        "ability",
        "ability:warrior.heroic_strike",
        "--vs",
        vs,
        "--class",
        "class:mage",
    ]);
    assert!(mage.contains("caster class:mage level 13:"), "{mage}");
    let line = |t: &str| {
        t.lines()
            .find(|l| l.starts_with("damage"))
            .unwrap()
            .to_owned()
    };
    assert_ne!(line(&warrior), line(&mage));

    let out = cli(&["ability", "ability:common.flee", "--vs", vs]);
    assert_eq!(out.status.code(), Some(1), "no class in the id, none given");
}

// [ABIL-051] Mark of the Wild is +12% armor, +5% health: a level 13 warrior goes
// from 440 to 492 armor, 326 to 342 health, truncating.
#[test]
fn aura_explain_prints_the_stat_change() {
    let text = stdout(&[
        "aura",
        "aura:boon.mark_of_the_wild",
        "--explain",
        "--class",
        "class:warrior",
        "--level",
        "13",
    ]);
    assert!(
        text.contains("holding one stack: armor 440 -> 492"),
        "{text}"
    );
    assert!(
        text.contains("holding one stack: health 326 -> 342"),
        "{text}"
    );
    assert!(!text.contains("attack power 72 ->"), "{text}");
}

// [ABIL-051] A periodic effect is resolved too: Insect Swarm is 10% SP nature,
// which a class with no spell power does nothing with, and it cannot crit.
#[test]
fn aura_explain_resolves_a_periodic_effect() {
    let text = stdout(&[
        "aura",
        "aura:druid.insect_swarm",
        "--explain",
        "--class",
        "class:warrior",
        "--level",
        "13",
    ]);
    assert!(text.contains("every 20 ticks, on itself:"), "{text}");
    assert!(
        text.contains("damage (Nature, Spell): 0..0 (mid 0), crit 0..0 at 0 bp"),
        "{text}"
    );
}

// [ABIL-051] Bad ids are an error naming the id, and `aura` asks for `--explain`.
#[test]
fn unknown_ids_and_missing_flags_are_errors() {
    for args in [
        &["ability", "ability:nope", "--vs", "creature:ragefire_trogg"][..],
        &[
            "ability",
            "ability:creature.strike",
            "--vs",
            "creature:nope",
        ],
        &["aura", "aura:nope", "--explain"],
        &["aura", "aura:boon.mark_of_the_wild"],
    ] {
        let out = cli(args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
    }
    let err = cli(&["aura", "aura:nope", "--explain"]);
    assert!(String::from_utf8_lossy(&err.stderr).contains("no aura `aura:nope`"));
}
