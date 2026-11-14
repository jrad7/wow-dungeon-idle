//! `--hall-view FILE` (issue #21 round 2, spec 09 §7): a view the recorder kept (`record --view`,
//! `K`) written into a dungeon's `dungeon.json` as its item's `hall_view`. The file is edited line by
//! line, so its layout stays: an existing `hall_view` is replaced where it stands, else the view goes
//! last in the item. The edit is proven against the same change to the parsed JSON.

use anyhow::{Context, Result, bail};
use idle_content::HallView;

/// The item's keys are this deep in a content file (`{"kind", "items": [{ ... }]}`).
const KEY_INDENT: &str = "      ";
const KEY: &str = "\"hall_view\": ";

/// A kept view, read as content reads it: unknown keys or a float in the camera are refused.
pub fn read(text: &str) -> Result<HallView> {
    serde_json::from_str(text).context("a kept view as `hall_view` holds one")
}

/// `text` (a `dungeon.json` with one item) with `view` as the item's `hall_view`.
pub fn apply(text: &str, view: &HallView) -> Result<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let block = render(view)?;
    let start = format!("{KEY_INDENT}{KEY}");
    if let Some(at) = lines.iter().position(|l| l.starts_with(&start)) {
        let end = (at..lines.len())
            .find(|&k| {
                lines[k] == format!("{KEY_INDENT}}}") || lines[k] == format!("{KEY_INDENT}}},")
            })
            .context("an unclosed hall_view")?;
        let comma = lines[end].ends_with(',');
        let mut new = block;
        if comma {
            new.last_mut().expect("a block").push(',');
        }
        lines.splice(at..=end, new);
    } else {
        // The item closes at the line before the `items` array does.
        let close = lines
            .iter()
            .rposition(|l| l == "  ]")
            .context("no `items` array")?;
        let item_end = close - 1;
        if lines[item_end].trim() != "}" || item_end == 0 {
            bail!("one item in `items`, closed on its own line");
        }
        let last = item_end - 1;
        lines[last].push(',');
        lines.splice(item_end..item_end, block);
    }
    let mut out = lines.join("\n");
    if text.ends_with('\n') {
        out.push('\n');
    }
    prove(text, &out, view)?;
    Ok(out)
}

/// The view's lines, at the item's key depth.
fn render(view: &HallView) -> Result<Vec<String>> {
    let pretty = serde_json::to_string_pretty(view)?;
    let mut out = Vec::new();
    for (k, line) in pretty.lines().enumerate() {
        out.push(if k == 0 {
            format!("{KEY_INDENT}{KEY}{line}")
        } else {
            format!("{KEY_INDENT}{line}")
        });
    }
    Ok(out)
}

/// The edit is the parsed file with `hall_view` set, and nothing else.
fn prove(old: &str, new: &str, view: &HallView) -> Result<()> {
    let mut want: serde_json::Value = serde_json::from_str(old).context("dungeon.json parses")?;
    want["items"][0]["hall_view"] = serde_json::to_value(view)?;
    let got: serde_json::Value =
        serde_json::from_str(new).context("the edited dungeon.json parses")?;
    if got != want {
        bail!("the line edit did not come out as the parsed one; dungeon.json left as it was");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEPT: &str = r#"{
  "camera": {
    "fov_deg": 60,
    "look_at_milli": [1000, -2000, 32000],
    "pos_milli": [-10000, -2000, 36000]
  },
  "map_id": 1,
  "wmo": "world/wmo/kalimdor/orgrimmar/orgrimmar.wmo"
}
"#;

    const FILE: &str = r#"{
  "kind": "dungeon",
  "items": [
    {
      "id": "dungeon:x",
      "art": "Interface/x.blp",
      "source": {
        "notes": "n"
      }
    }
  ]
}
"#;

    // [CONTENT-022] What `record --view`'s `K` writes reads as content's `HallView`, and anything
    // else is refused.
    #[test]
    fn a_kept_view_reads_as_a_hall_view() {
        let view = read(KEPT).unwrap();
        assert_eq!(view.map_id, 1);
        assert_eq!(view.camera.pos_milli, [-10_000, -2_000, 36_000]);
        assert_eq!(view.camera.fov_deg, 60);
        assert!(read(&KEPT.replace("60", "60.5")).is_err());
        assert!(read(&KEPT.replace("\"map_id\"", "\"extra\": 1, \"map_id\"")).is_err());
    }

    // [CONTENT-022] The view goes last in the item with only its own lines added (and a comma); a
    // second write replaces it in place, so a re-kept view changes only the camera's lines.
    #[test]
    fn a_view_is_added_then_replaced_in_place() {
        let view = read(KEPT).unwrap();
        let once = apply(FILE, &view).unwrap();
        let old: Vec<&str> = FILE.lines().collect();
        let new: Vec<&str> = once.lines().collect();
        assert_eq!(new[..8], old[..8]);
        assert_eq!(new[8], "      },");
        assert_eq!(new[9], "      \"hall_view\": {");
        assert_eq!(new[new.len() - 3..], old[old.len() - 3..]);
        assert!(once.ends_with("]\n}\n"));
        let parsed: serde_json::Value = serde_json::from_str(&once).unwrap();
        assert_eq!(parsed["items"][0]["hall_view"]["map_id"], 1);

        let mut moved = view.clone();
        moved.camera.pos_milli[0] = -12_000;
        let twice = apply(&once, &moved).unwrap();
        let changed: Vec<(&str, &str)> = once
            .lines()
            .zip(twice.lines())
            .filter(|(a, b)| a != b)
            .collect();
        assert_eq!(once.lines().count(), twice.lines().count());
        assert_eq!(changed.len(), 1, "{changed:?}");
        assert!(changed[0].1.contains("-12000"));
        assert_eq!(
            apply(&twice, &moved).unwrap(),
            twice,
            "the same view, the same bytes"
        );
    }

    // [CONTENT-022] Each base dungeon takes a view with no other line changed but the one before it.
    #[test]
    fn every_base_dungeon_takes_a_view() {
        let view = read(KEPT).unwrap();
        let dir = format!("{}/../../content/base/dungeons", env!("CARGO_MANIFEST_DIR"));
        let mut folders: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        folders.sort();
        assert!(!folders.is_empty());
        for d in &folders {
            let path = format!("{dir}/{d}/dungeon.json");
            let text = std::fs::read_to_string(&path).unwrap();
            let out = apply(&text, &view).unwrap();
            let (old, new): (Vec<&str>, Vec<&str>) =
                (text.lines().collect(), out.lines().collect());
            // Every base dungeon has a view since I21.11, so the kept one replaces it where it
            // stands: the lines before and after the view are as they were.
            let at = old
                .iter()
                .position(|l| l.starts_with("      \"hall_view\": "))
                .unwrap_or_else(|| panic!("{d} has a hall_view"));
            let tail = old.len()
                - old[at..]
                    .iter()
                    .position(|l| l.starts_with("      }"))
                    .unwrap()
                - at;
            assert_eq!(new[..at], old[..at], "{d}");
            assert_eq!(new[at], "      \"hall_view\": {", "{d}");
            assert_eq!(new[new.len() - tail..], old[old.len() - tail..], "{d}");
            let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
            assert_eq!(
                parsed["items"][0]["hall_view"]["camera"]["fov_deg"], 60,
                "{d}"
            );
        }
    }
}
