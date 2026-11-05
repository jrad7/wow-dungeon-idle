//! Holds the hand-written abilities to the client's spells (spec 09 §6, `[ABIL-033]`, ADR-0047).
//! Abilities are authored by hand and carry no spell entry, so `ability_spells.json` says which
//! spell each one is, or why it is none, and each `visual.spell_visual` must be that spell's.
//! The export writes no ability: this only checks, and fails before anything is planned.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use idle_content::abilities::AbilityDef;
use idle_content::file::ContentFile;

use crate::dump::Dump;
use crate::inputs::AbilitySpells;
use crate::report::Report;

/// The report's list of abilities that are no spell, each with its reason.
pub const NO_SPELL: &str = "Ability with no spell";

/// How many abilities an export checked, by whether they name a spell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AbilitiesChecked {
    pub with_spell: usize,
    pub without: usize,
}

/// Every `*.json` under `dir`, in sorted order, subfolders included.
fn json_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut paths = std::fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .map(|entry| Ok(entry?.path()))
        .collect::<Result<Vec<_>>>()?;
    paths.sort();
    for path in paths {
        if path.is_dir() {
            json_files(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "json") {
            out.push(path);
        }
    }
    Ok(())
}

/// The pack's hand-written abilities; none if it has no `abilities/` folder.
pub fn read_abilities(pack: &Path) -> Result<Vec<AbilityDef>> {
    let dir = pack.join("abilities");
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut paths = Vec::new();
    json_files(&dir, &mut paths)?;
    let mut abilities = Vec::new();
    for path in &paths {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let file: ContentFile<AbilityDef> =
            serde_json::from_str(&text).with_context(|| format!("in {}", path.display()))?;
        abilities.extend(file.items);
    }
    Ok(abilities)
}

/// What needs no dump to see: every ability has a row, every row an ability, and an ability that
/// is no spell shows none. Runs in `just check`, where the dump is not available.
pub fn coverage_problems(abilities: &[AbilityDef], spells: &AbilitySpells) -> Vec<String> {
    let mut problems = Vec::new();
    for ability in abilities {
        match spells.by_ability.get(&ability.id) {
            None => problems.push(format!("{} has no row", ability.id)),
            Some(row) if row.spell.is_none() && ability.visual.spell_visual != 0 => {
                problems.push(format!(
                    "{} names no spell but has spell_visual {}",
                    ability.id, ability.visual.spell_visual
                ));
            }
            Some(_) => {}
        }
    }
    for id in spells.by_ability.keys() {
        if !abilities.iter().any(|ability| ability.id == *id) {
            problems.push(format!("{id} is not an ability in the pack"));
        }
    }
    problems
}

/// `spell_template`'s `spellVisual1` by entry, at the build [`crate::source::TABLES`] filters to.
fn spell_visuals(dump: &Dump) -> Result<BTreeMap<i64, i64>> {
    dump.table("spell_template")?
        .rows()
        .map(|row| Ok((row.int("entry")?, row.int("spellVisual1")?)))
        .collect()
}

/// Spec 09 §6: every hand-written ability's `visual.spell_visual` is `spellVisual1` of the spell
/// `ability_spells.json` names. Those that are no spell go in the report with their reasons.
pub fn check_ability_visuals(
    dump: &Dump,
    spells: &AbilitySpells,
    pack: &Path,
    report: &mut Report,
) -> Result<AbilitiesChecked> {
    let abilities = read_abilities(pack)?;
    if abilities.is_empty() {
        return Ok(AbilitiesChecked::default());
    }
    let mut wrong = coverage_problems(&abilities, spells);
    let visuals = spell_visuals(dump)?;
    let mut checked = AbilitiesChecked::default();
    for ability in &abilities {
        let Some(row) = spells.by_ability.get(&ability.id) else {
            continue;
        };
        let Some(spell) = row.spell else {
            checked.without += 1;
            let reason = row.notes.as_deref().unwrap_or_default();
            report.add(NO_SPELL, format!("{}: {reason}", ability.id));
            continue;
        };
        checked.with_spell += 1;
        match visuals.get(&spell) {
            None => wrong.push(format!("{}: spell {spell} has no row", ability.id)),
            Some(visual) if *visual != i64::from(ability.visual.spell_visual) => {
                wrong.push(format!(
                    "{}: spell {spell} has spellVisual1 {visual}, not {}",
                    ability.id, ability.visual.spell_visual
                ));
            }
            Some(_) => {}
        }
    }
    ensure!(wrong.is_empty(), "abilities: {}", wrong.join("; "));
    Ok(checked)
}
