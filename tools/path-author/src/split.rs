//! No long empty stretches (ADR-0048 D2, spec 13 §3.2 `[V1-011]`, spec 09 §7): an encounter-free segment
//! longer than [`LONGEST_EMPTY`] ticks, the entrance excepted, is split before the walk is authored.
//!
//! - One that ends at a boss becomes a front segment with encounters in the same zone, then the approach,
//!   which keeps its id, its node and [`APPROACH_TICKS`] (spec 13 §3.2's 60–120). The two share the
//!   stretch to the boss in proportion to `length_ticks` like any shared segments, so the cut is by
//!   distance along the walk.
//! - One with no node needs no approach, as nothing waits at its end: it takes encounters whole.
//!
//! `dungeon.json` is edited as text, line by line, so its layout and key order stay as written; the edit
//! is then proven against the same change made to the parsed file.

use anyhow::{Context, Result, bail};
use idle_content::run::{DungeonDef, Node};
use serde_json::Value;

/// The longest an encounter-free segment but the entrance may be (`[V1-011]`).
pub const LONGEST_EMPTY: u32 = 150;
/// The approach a split leaves before its boss: the middle of spec 13 §3.2's 60–120.
pub const APPROACH_TICKS: u32 = 90;

/// One change to a dungeon's segment list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Split {
    /// Insert `front` (encounters, same zone, `front_ticks`) before segment `index`, which keeps
    /// [`APPROACH_TICKS`].
    Front {
        index: usize,
        id: String,
        front: String,
        zone: String,
        front_ticks: u32,
    },
    /// Segment `index` has no node: it rolls encounters whole.
    Open { index: usize, id: String },
}

/// The front segment's id: the approach's without `_approach`, then `_passage`.
pub fn front_id(id: &str) -> String {
    format!("{}_passage", id.strip_suffix("_approach").unwrap_or(id))
}

/// Every split `def` needs; empty once it has been split.
pub fn splits(def: &DungeonDef) -> Result<Vec<Split>> {
    let mut out = Vec::new();
    for (index, seg) in def.segments.iter().enumerate().skip(1) {
        if seg.encounters || seg.length_ticks <= LONGEST_EMPTY {
            continue;
        }
        match &seg.node {
            Some(Node::Boss(_)) => {
                let front = front_id(&seg.id);
                if def.segments.iter().any(|s| s.id == front) {
                    bail!(
                        "{}: segment {} needs a front segment, and {front} is taken",
                        def.id.as_str(),
                        seg.id
                    );
                }
                out.push(Split::Front {
                    index,
                    id: seg.id.clone(),
                    front,
                    zone: seg.zone.clone(),
                    front_ticks: seg.length_ticks - APPROACH_TICKS,
                });
            }
            None => out.push(Split::Open {
                index,
                id: seg.id.clone(),
            }),
            Some(_) => bail!(
                "{}: segment {} is encounter-free, {} ticks, and ends at a node the split does not cover",
                def.id.as_str(),
                seg.id,
                seg.length_ticks
            ),
        }
    }
    Ok(out)
}

/// Where one segment's object sits in the file: its lines, `[start, end]`, and their indent.
struct ObjectLines {
    start: usize,
    end: usize,
    indent: String,
}

fn segment_objects(lines: &[String]) -> Result<Vec<ObjectLines>> {
    let open = lines
        .iter()
        .position(|l| l.trim_start() == "\"segments\": [")
        .context("no `\"segments\": [` line")?;
    let indent = format!("{}  ", leading(&lines[open]));
    let mut out = Vec::new();
    let mut at = open + 1;
    loop {
        let line = lines.get(at).context("the segments never close")?;
        if line.trim_start().starts_with(']') {
            return Ok(out);
        }
        if line != &format!("{indent}{{") {
            bail!("line {}: expected a segment's `{{`", at + 1);
        }
        let close = (at + 1..lines.len())
            .find(|&k| lines[k] == format!("{indent}}}") || lines[k] == format!("{indent}}},"))
            .with_context(|| format!("line {}: the segment never closes", at + 1))?;
        out.push(ObjectLines {
            start: at,
            end: close,
            indent: indent.clone(),
        });
        at = close + 1;
    }
}

fn leading(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// The line `"key": ...` directly inside the object, if any.
fn key_line(lines: &[String], obj: &ObjectLines, key: &str) -> Option<usize> {
    let prefix = format!("{}  \"{key}\": ", obj.indent);
    (obj.start + 1..obj.end).find(|&k| lines[k].starts_with(&prefix))
}

/// Replace a `"key": value` line's value, keeping its trailing comma.
fn set_value(line: &str, value: &str) -> Result<String> {
    let colon = line.find("\": ").context("not a key line")? + 3;
    let comma = if line.ends_with(',') { "," } else { "" };
    Ok(format!("{}{value}{comma}", &line[..colon]))
}

/// `text` (a `dungeon.json` holding `def`) with `splits` made, `clear_at_node` following.
pub fn apply(text: &str, def: &DungeonDef, splits: &[Split]) -> Result<String> {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let objects = segment_objects(&lines)?;
    if objects.len() != def.segments.len() {
        bail!(
            "{}: {} segment objects in the file, {} in content",
            def.id.as_str(),
            objects.len(),
            def.segments.len()
        );
    }
    // Last first, so earlier line numbers hold.
    let mut sorted: Vec<&Split> = splits.iter().collect();
    sorted.sort_by_key(|s| std::cmp::Reverse(index_of(s)));
    for split in sorted {
        let obj = &objects[index_of(split)];
        let id_line = key_line(&lines, obj, "id").context("a segment with no id")?;
        let want = format!(
            "{}  \"id\": {}",
            obj.indent,
            serde_json::to_string(id_of(split))?
        );
        if lines[id_line].trim_end_matches(',') != want {
            bail!("line {}: expected {want}", id_line + 1);
        }
        match split {
            Split::Front {
                front,
                zone,
                front_ticks,
                ..
            } => {
                let at = key_line(&lines, obj, "length_ticks").context("no length_ticks")?;
                lines[at] = set_value(&lines[at], &APPROACH_TICKS.to_string())?;
                let i = &obj.indent;
                let block = [
                    format!("{i}{{"),
                    format!("{i}  \"id\": {},", serde_json::to_string(front)?),
                    format!("{i}  \"zone\": {},", serde_json::to_string(zone)?),
                    format!("{i}  \"length_ticks\": {front_ticks}"),
                    format!("{i}}},"),
                ];
                lines.splice(obj.start..obj.start, block);
            }
            Split::Open { .. } => {
                let at = key_line(&lines, obj, "encounters").context("no encounters key")?;
                if lines[at].trim_end_matches(',')
                    != format!("{}  \"encounters\": false", obj.indent)
                {
                    bail!("line {}: expected `\"encounters\": false`", at + 1);
                }
                let last = !lines[at].ends_with(',');
                lines.remove(at);
                if last {
                    let before = &mut lines[at - 1];
                    if let Some(stripped) = before.strip_suffix(',') {
                        *before = stripped.to_owned();
                    }
                }
            }
        }
    }
    if let Some(clear) = def.clear_at_node {
        let moved = splits
            .iter()
            .filter(|s| matches!(s, Split::Front { index, .. } if *index <= usize::from(clear)))
            .count();
        if moved > 0 {
            let at = lines
                .iter()
                .position(|l| l.trim_start().starts_with("\"clear_at_node\": "))
                .context("no clear_at_node line")?;
            let new = usize::from(clear) + moved;
            lines[at] = set_value(&lines[at], &new.to_string())?;
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    prove(text, &out, splits)?;
    Ok(out)
}

fn index_of(split: &Split) -> usize {
    match split {
        Split::Front { index, .. } | Split::Open { index, .. } => *index,
    }
}

fn id_of(split: &Split) -> &str {
    match split {
        Split::Front { id, .. } | Split::Open { id, .. } => id,
    }
}

/// The text edit equals the same change made to the parsed file.
fn prove(old: &str, new: &str, splits: &[Split]) -> Result<()> {
    let mut want: Value = serde_json::from_str(old)?;
    let got: Value = serde_json::from_str(new).context("the split file does not parse")?;
    let item = want
        .pointer_mut("/items/0")
        .context("dungeon.json has no item")?;
    let mut sorted: Vec<&Split> = splits.iter().collect();
    sorted.sort_by_key(|s| std::cmp::Reverse(index_of(s)));
    let mut inserted = Vec::new();
    {
        let segs = item
            .get_mut("segments")
            .and_then(Value::as_array_mut)
            .context("no segments")?;
        for split in sorted {
            let i = index_of(split);
            match split {
                Split::Front {
                    front,
                    zone,
                    front_ticks,
                    ..
                } => {
                    segs[i]["length_ticks"] = Value::from(APPROACH_TICKS);
                    let mut seg = serde_json::Map::new();
                    seg.insert("id".into(), Value::from(front.as_str()));
                    seg.insert("zone".into(), Value::from(zone.as_str()));
                    seg.insert("length_ticks".into(), Value::from(*front_ticks));
                    segs.insert(i, Value::Object(seg));
                    inserted.push(i);
                }
                Split::Open { .. } => {
                    segs[i]
                        .as_object_mut()
                        .context("a segment is not an object")?
                        .remove("encounters");
                }
            }
        }
    }
    if let Some(clear) = item.get("clear_at_node").and_then(Value::as_u64) {
        let moved = inserted.iter().filter(|&&i| i as u64 <= clear).count() as u64;
        item["clear_at_node"] = Value::from(clear + moved);
    }
    if want != got {
        bail!("the text edit of dungeon.json differs from the parsed change");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
  "kind": "dungeon",
  "items": [
    {
      "id": "dungeon:test",
      "name": "Test",
      "tier": 1,
      "level_range": [
        1,
        2
      ],
      "factions": [
        "horde"
      ],
      "interior": {
        "wmo": "x.wmo",
        "map_id": 1
      },
      "zones": [
        "entry",
        "a"
      ],
      "pack_table": [],
      "segments": [
        {
          "id": "entrance",
          "zone": "entry",
          "length_ticks": 300,
          "encounters": false
        },
        {
          "id": "hall",
          "zone": "a",
          "length_ticks": 200
        },
        {
          "id": "long_way",
          "zone": "a",
          "length_ticks": 400,
          "encounters": false
        },
        {
          "id": "boss_approach",
          "zone": "a",
          "length_ticks": 250,
          "encounters": false,
          "node": {
            "boss": "pack:test.boss"
          }
        },
        {
          "id": "exit",
          "zone": "a",
          "length_ticks": 10,
          "encounters": false,
          "node": "exit"
        }
      ],
      "clear_loot": "loot:x",
      "clear_guild_xp": 1,
      "wipe_guild_xp": 1,
      "clear_at_node": 3
    }
  ]
}
"#;

    fn def(text: &str) -> DungeonDef {
        let v: Value = serde_json::from_str(text).unwrap();
        serde_json::from_value(v["items"][0].clone()).unwrap()
    }

    // [V1-011] Spec 09 §7: the entrance and short or rolling segments stay; a long approach gets a
    // front segment with encounters and keeps 90 ticks; a long segment with no node rolls whole;
    // clear_at_node follows; the result has nothing left to split.
    #[test]
    fn splits_long_empty_segments_and_only_those() {
        let d = def(FILE);
        let s = splits(&d).unwrap();
        assert_eq!(
            s,
            vec![
                Split::Open {
                    index: 2,
                    id: "long_way".into()
                },
                Split::Front {
                    index: 3,
                    id: "boss_approach".into(),
                    front: "boss_passage".into(),
                    zone: "a".into(),
                    front_ticks: 160,
                },
            ]
        );
        let out = apply(FILE, &d, &s).unwrap();
        let after = def(&out);
        let ids: Vec<(&str, u32, bool)> = after
            .segments
            .iter()
            .map(|s| (s.id.as_str(), s.length_ticks, s.encounters))
            .collect();
        assert_eq!(
            ids,
            vec![
                ("entrance", 300, false),
                ("hall", 200, true),
                ("long_way", 400, true),
                ("boss_passage", 160, true),
                ("boss_approach", 90, false),
                ("exit", 10, false),
            ]
        );
        assert_eq!(after.clear_at_node, Some(4));
        assert!(splits(&after).unwrap().is_empty());
        assert!(out.contains("          \"length_ticks\": 400\n        },\n"));
    }
}
