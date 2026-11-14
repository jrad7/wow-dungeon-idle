//! A baked recording locked in: `--from-recorded` sets `"recorded": true` for its dungeon in
//! `dungeons.json` once the bake is written, so later runs re-bake the walk instead of generating a
//! new one (ADR-0048 D9). The file is edited line by line, so its layout stays: an existing
//! `"recorded"` line is replaced where it stands, else the key goes last in the entry. The edit is
//! proven against the same change to the parsed JSON.

use anyhow::{Context, Result, bail};

/// An entry's keys are this deep in `dungeons.json` (`{"dungeons": [{ ... }]}`).
const KEY_INDENT: &str = "      ";
const ENTRY_INDENT: &str = "    ";

/// `text` (a `dungeons.json`) with `"recorded": true` for `dungeon`; `None` when it already is.
pub fn apply(text: &str, dungeon: &str) -> Result<Option<String>> {
    let parsed: serde_json::Value = serde_json::from_str(text).context("dungeons.json parses")?;
    let entries = parsed["dungeons"]
        .as_array()
        .context("dungeons.json has no `dungeons` array")?;
    let at = entries
        .iter()
        .position(|e| e["dungeon"] == dungeon)
        .with_context(|| format!("dungeons.json has no entry for {dungeon}"))?;
    if entries[at]["recorded"] == true {
        return Ok(None);
    }

    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let name = format!("{KEY_INDENT}\"dungeon\": \"{dungeon}\"");
    let start = lines
        .iter()
        .position(|l| l.trim_end_matches(',') == name)
        .with_context(|| format!("{dungeon}'s entry: its `\"dungeon\"` line on its own line"))?;
    let end = (start..lines.len())
        .find(|&k| lines[k].trim_end_matches(',') == format!("{ENTRY_INDENT}}}"))
        .with_context(|| format!("{dungeon}'s entry, closed on its own line"))?;
    let key = format!("{KEY_INDENT}\"recorded\": ");
    if let Some(k) = (start..end).find(|&k| lines[k].starts_with(&key)) {
        let comma = if lines[k].ends_with(',') { "," } else { "" };
        lines[k] = format!("{key}true{comma}");
    } else {
        lines[end - 1].push(',');
        lines.insert(end, format!("{key}true"));
    }
    let mut out = lines.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }

    let mut want = parsed;
    want["dungeons"][at]["recorded"] = serde_json::Value::Bool(true);
    let got: serde_json::Value =
        serde_json::from_str(&out).context("the edited dungeons.json parses")?;
    if got != want {
        bail!("the line edit did not come out as the parsed one; dungeons.json left as it was");
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
  "run_speed_yards_per_second": 8.0,
  "dungeons": [
    {
      "dungeon": "a",
      "entrance": [0.80, -8.23, -15.53],
      "bosses": {}
    },
    {
      "dungeon": "b",
      "recorded": false,
      "bosses": { "x": [1.00, 2.00, 3.00] }
    }
  ]
}
"#;

    #[test]
    fn the_key_goes_last_in_the_entry_and_nothing_else_moves() {
        let out = apply(FILE, "a").unwrap().unwrap();
        assert_eq!(
            out,
            FILE.replace(
                "      \"bosses\": {}\n",
                "      \"bosses\": {},\n      \"recorded\": true\n"
            )
        );
    }

    #[test]
    fn a_false_is_turned_true_where_it_stands() {
        let out = apply(FILE, "b").unwrap().unwrap();
        assert_eq!(
            out,
            FILE.replace("\"recorded\": false,", "\"recorded\": true,")
        );
    }

    #[test]
    fn a_locked_entry_is_left_alone_and_an_unknown_one_refused() {
        let locked = apply(FILE, "a").unwrap().unwrap();
        assert_eq!(apply(&locked, "a").unwrap(), None);
        assert!(apply(FILE, "nope").is_err());
    }

    // The real file's layout locks for every base dungeon. Some are locked in git already, so the
    // test unlocks them first; an entry with the key keeps its line count, one without gains a line.
    #[test]
    fn every_base_dungeon_can_be_locked() {
        let text =
            include_str!("../dungeons.json").replace("\"recorded\": true", "\"recorded\": false");
        let config: crate::Config = serde_json::from_str(include_str!("../dungeons.json")).unwrap();
        assert!(!config.dungeons.is_empty());
        for name in config.dungeons.iter().map(|d| d.dungeon.as_str()) {
            let had_key = serde_json::from_str::<serde_json::Value>(&text).unwrap()["dungeons"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["dungeon"] == name && e.get("recorded").is_some());
            let out = apply(&text, name).unwrap().unwrap();
            let grown = usize::from(!had_key);
            assert_eq!(out.lines().count(), text.lines().count() + grown, "{name}");
            assert_eq!(apply(&out, name).unwrap(), None, "{name} locked");
        }
    }

    // [PRES-030] Issue #31: every dungeon folder in content has an entry, and each entry's
    // `entrance_trigger` is the `areatrigger_teleport` id its `entrance_source` names, so the wenilla
    // examples' table (read from this file) zones in where the bake starts.
    #[test]
    fn every_content_dungeon_has_an_entry_and_its_trigger() {
        let config: crate::Config = serde_json::from_str(include_str!("../dungeons.json")).unwrap();
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/base/dungeons");
        let mut folders: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        folders.sort();
        let mut entries: Vec<String> = config.dungeons.iter().map(|d| d.dungeon.clone()).collect();
        entries.sort();
        assert_eq!(entries, folders);
        let mut aliases = std::collections::BTreeSet::new();
        for d in &config.dungeons {
            assert!(
                d.entrance_source
                    .contains(&format!("areatrigger_teleport {},", d.entrance_trigger)),
                "{}: {}",
                d.dungeon,
                d.entrance_source
            );
            for alias in &d.aliases {
                assert!(aliases.insert(alias.clone()), "alias {alias} used twice");
                assert!(!folders.contains(alias), "alias {alias} is a folder");
            }
        }
    }
}
