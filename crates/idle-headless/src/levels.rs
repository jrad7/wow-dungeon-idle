//! `levels --content DIR --to N [--write] [--strict]` (issue #31): what
//! raising the level cap to `N` needs (spec 08 §3.2).
//!
//! 1. Base stats (spec 04 §4.1): each `classes/*.json` table is extended
//!    from its last row to `N` by repeating the last row-to-row step of
//!    every stat. Without `--write` the rows are printed; with it they are
//!    inserted into the files as text, so everything else in a file stays
//!    byte for byte as it was. Existing rows are never rewritten.
//! 2. The readiness report: the cap, `xp_to_next`, the talent tiers to `N`
//!    (two talents per spec, spec 08 §3.3), the `random_gear_bands` and
//!    their items (§3.6), the `bracket_blue` preset's top required level,
//!    and each dungeon's `level_range` against `N` (spec 14 §3.2). Exit 0;
//!    with `--strict`, 1 when anything is missing.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use serde::de::{Deserializer, MapAccess, Visitor};
use serde_json::Value;

use idle_content::ContentDb;
use idle_content::id::kind;

use crate::EXIT_USAGE;

const USAGE: &str = "levels --content DIR --to N [--write] [--strict]";
/// Talents each spec offers at a tier (spec 08 §3.3, the content convention).
const TALENTS_PER_SPEC: usize = 2;

pub(crate) fn levels(args: &[String]) -> ExitCode {
    let mut content = PathBuf::from("content/base");
    let mut to = None;
    let mut write = false;
    let mut strict = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--write" => write = true,
            "--strict" => strict = true,
            "--content" | "--to" => {
                let Some(value) = it.next() else {
                    eprintln!("levels: `{arg}` needs a value\nusage: {USAGE}");
                    return ExitCode::from(EXIT_USAGE);
                };
                if arg == "--content" {
                    content = PathBuf::from(value);
                } else {
                    match value.parse::<u8>() {
                        Ok(n) if n >= 1 => to = Some(n),
                        _ => {
                            eprintln!("levels: `--to` takes a level 1..=255, not `{value}`");
                            return ExitCode::from(EXIT_USAGE);
                        }
                    }
                }
            }
            _ => {
                eprintln!("levels: unknown argument `{arg}`\nusage: {USAGE}");
                return ExitCode::from(EXIT_USAGE);
            }
        }
    }
    let Some(to) = to else {
        eprintln!("levels: expected `--to N`\nusage: {USAGE}");
        return ExitCode::from(EXIT_USAGE);
    };
    match run(&content, to, write) {
        Ok(missing) if strict && missing > 0 => {
            println!("failed: --strict and {missing} thing(s) missing");
            ExitCode::from(1)
        }
        Ok(_) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("idle-headless: {err:#}");
            ExitCode::FAILURE
        }
    }
}

/// Prints the base-stat rows and the report; returns how many things are missing.
fn run(content: &Path, to: u8, write: bool) -> Result<usize> {
    let mut missing = Vec::new();
    println!("base stats to level {to}:");
    let mut added = 0usize;
    for file in class_files(content)? {
        let text = std::fs::read_to_string(&file)
            .with_context(|| format!("reading {}", file.display()))?;
        let ext = extend_file(&text, to).with_context(|| format!("in {}", file.display()))?;
        for class in &ext.classes {
            for note in &class.notes {
                println!("  note: {}: {note}", class.id);
            }
            if class.rows.is_empty() {
                continue;
            }
            for row in &class.rows {
                println!("  {} + {}", class.id, row.one_line());
            }
            added += class.rows.len();
            if !write {
                missing.push(format!(
                    "{}: no base_stats row for level(s) {}..={to} (`--write` adds them)",
                    class.id, class.rows[0].level
                ));
            }
        }
        if write && ext.text != text {
            std::fs::write(&file, &ext.text)
                .with_context(|| format!("writing {}", file.display()))?;
        }
    }
    match (added, write) {
        (0, _) => println!("  every class has rows to {to}; nothing to add"),
        (n, true) => println!("  wrote {n} row(s)"),
        (n, false) => println!("  {n} row(s) to add; not written (pass --write)"),
    }

    let db = idle_content::load_dir(content).map_err(|errors| {
        for e in &errors {
            eprintln!("{e}");
        }
        anyhow::anyhow!("{} content error(s) in {}", errors.len(), content.display())
    })?;
    report(&db, to, &mut missing);

    if missing.is_empty() {
        println!("missing: nothing for level {to}");
    } else {
        println!("missing for level {to}:");
        for m in &missing {
            println!("  - {m}");
        }
    }
    Ok(missing.len())
}

fn class_files(content: &Path) -> Result<Vec<PathBuf>> {
    let dir = content.join("classes");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "json") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

// --- the readiness report --------------------------------------------------

fn report(db: &ContentDb, to: u8, missing: &mut Vec<String>) {
    let tuning = db.tuning();
    let p = &tuning.progression;
    println!("level_cap: {} (target {to})", p.level_cap);
    if p.level_cap < to {
        missing.push(format!(
            "tuning:progression.level_cap is {}; set it to {to}",
            p.level_cap
        ));
    }
    println!(
        "xp_to_next: {} entries (levels 1..={})",
        p.xp_to_next.len(),
        p.xp_to_next.len()
    );
    if p.xp_to_next.len() < usize::from(to) {
        missing.push(format!(
            "tuning:progression.xp_to_next has {} entries; needs {to}",
            p.xp_to_next.len()
        ));
    }

    // Talent tiers: every listed tier up to `to`, and, when `to` raises the
    // cap, one at `to` itself (spec 08 §3.2: raising the cap adds a tier at
    // the cap). A target at or below the cap needs no new tier (issue #32).
    let mut tiers: Vec<u8> = p
        .talent_tiers
        .iter()
        .copied()
        .filter(|&t| t <= to)
        .collect();
    if to > p.level_cap && !tiers.contains(&to) {
        tiers.push(to);
    }
    let mut counts: BTreeMap<(&str, u8), usize> = BTreeMap::new();
    for (_, t) in db.table::<kind::Talent>().iter() {
        *counts.entry((t.spec.as_str(), t.tier)).or_default() += 1;
    }
    let specs: Vec<&str> = db
        .table::<kind::Class>()
        .iter()
        .flat_map(|(_, c)| c.specs.iter().map(|s| s.id.as_str()))
        .collect();
    println!("talent_tiers: {:?}", p.talent_tiers);
    for &tier in &tiers {
        let listed = p.talent_tiers.contains(&tier);
        let short: Vec<String> = specs
            .iter()
            .filter_map(|&s| {
                let n = counts.get(&(s, tier)).copied().unwrap_or(0);
                (n < TALENTS_PER_SPEC).then(|| format!("{s} ({n})"))
            })
            .collect();
        let status = if short.is_empty() {
            format!("{} specs x {TALENTS_PER_SPEC}+ talents", specs.len())
        } else {
            format!("{} of {} specs short", short.len(), specs.len())
        };
        println!(
            "  tier {tier}: {}{status}",
            if listed { "" } else { "not in talent_tiers; " }
        );
        if !listed {
            missing.push(format!(
                "tier {tier} is not in tuning:progression.talent_tiers"
            ));
        }
        if !short.is_empty() {
            missing.push(format!(
                "tier {tier}: specs with fewer than {TALENTS_PER_SPEC} talents: {}",
                short.join(", ")
            ));
        }
    }

    // Random gear bands and their items (spec 08 §3.6).
    let bands = &tuning.loot.random_gear_bands;
    println!("random_gear_bands:");
    let gear: Vec<_> = db
        .table::<kind::Item>()
        .iter()
        .map(|(_, i)| i)
        .filter(|i| i.tags.iter().any(|t| t == "random_gear"))
        .collect();
    for &[lo, hi] in bands {
        let in_band: Vec<_> = gear
            .iter()
            .filter(|i| (lo..=hi).contains(&i.required_level))
            .collect();
        println!("  [{lo}, {hi}]: {} item(s)", in_band.len());
        let mut by_armor: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
        for i in &in_band {
            *by_armor
                .entry(name(&i.armor_type))
                .or_default()
                .entry(name(&i.slot_kind))
                .or_default() += 1;
        }
        for (armor, slots) in &by_armor {
            let list: Vec<String> = slots.iter().map(|(s, n)| format!("{s} {n}")).collect();
            println!("    {armor}: {}", list.join(", "));
        }
        if lo <= to && in_band.is_empty() {
            missing.push(format!(
                "random_gear_bands [{lo}, {hi}] has no random_gear items"
            ));
        }
    }
    if !bands.iter().any(|&[lo, hi]| (lo..=hi).contains(&to)) {
        let next = bands
            .iter()
            .map(|b| b[1])
            .max()
            .map_or(1, |h| h.saturating_add(1));
        let hint = if next <= to {
            format!(" (e.g. [{next}, {}])", next.saturating_add(4).max(to))
        } else {
            String::new()
        };
        missing.push(format!(
            "no tuning:loot.random_gear_bands band covers level {to}{hint}"
        ));
    }

    // The bracket preset's top required level (spec 12 §3.6, informational).
    match tuning.gear_presets.sets.get("bracket_blue") {
        Some(set) => {
            let top = set
                .items
                .iter()
                .filter_map(|id| db.by_id::<kind::Item>(id))
                .map(|i| i.required_level)
                .max()
                .unwrap_or(0);
            println!(
                "gear_presets.bracket_blue: {} item(s), highest required level {top}",
                set.items.len()
            );
        }
        None => println!("gear_presets.bracket_blue: none"),
    }

    // Dungeons against the target (spec 14 §3.2: a band's top is at most the cap).
    println!("dungeons:");
    let mut dungeons: Vec<_> = db.table::<kind::Dungeon>().iter().map(|(_, d)| d).collect();
    dungeons.sort_by_key(|d| (d.tier, d.id.as_str().to_owned()));
    for d in dungeons {
        let [lo, hi] = d.level_range;
        let over = hi > to;
        println!(
            "  {} (tier {}): levels {lo}-{hi}{}",
            d.id,
            d.tier,
            if over { " (above the target)" } else { "" }
        );
        if over {
            missing.push(format!(
                "{}: level_range tops out at {hi}, above {to}",
                d.id
            ));
        }
    }
}

/// An enum's serde (snake_case) name.
fn name(value: &impl serde::Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(s)) => s,
        other => format!("{other:?}"),
    }
}

// --- extending base-stat tables --------------------------------------------

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub(crate) level: u8,
    /// The stats in the last row's key order.
    pub(crate) stats: Vec<(String, i64)>,
}

impl Row {
    fn one_line(&self) -> String {
        let stats: Vec<String> = self.stats.iter().map(|(k, v)| format!("{k} {v}")).collect();
        format!("level {}: {}", self.level, stats.join(", "))
    }
}

pub(crate) struct ClassExtension {
    pub(crate) id: String,
    pub(crate) rows: Vec<Row>,
    pub(crate) notes: Vec<String>,
}

pub(crate) struct FileExtension {
    pub(crate) text: String,
    pub(crate) classes: Vec<ClassExtension>,
}

/// The class file `text` with every class's `base_stats` extended to `to`.
/// New rows are inserted after the last one, formatted like it; the rest of
/// the text is unchanged, so a file that needs no rows comes back identical.
pub(crate) fn extend_file(text: &str, to: u8) -> Result<FileExtension> {
    let parsed: Value = serde_json::from_str(text)?;
    let items = parsed
        .get("items")
        .and_then(Value::as_array)
        .context("no `items` array")?;
    let arrays = base_stats_arrays(text)?;
    if arrays.len() != items.len() {
        bail!(
            "{} classes but {} `base_stats` arrays",
            items.len(),
            arrays.len()
        );
    }
    let mut inserts: Vec<(usize, String)> = Vec::new();
    let mut classes = Vec::new();
    for (item, span) in items.iter().zip(&arrays) {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_owned();
        let (rows, notes) =
            plan_rows(&span.row_spans, text, to).with_context(|| format!("{id}: base_stats"))?;
        if !rows.is_empty() {
            let last = span.row_spans.last().context("no rows")?;
            let indent = line_indent(text, last.start);
            let unit = inner_indent(text, last.start).saturating_sub(indent.len());
            let mut out = String::new();
            for row in &rows {
                out.push_str(",\n");
                out.push_str(&render_row(row, indent, unit));
            }
            inserts.push((last.end, out));
        }
        classes.push(ClassExtension { id, rows, notes });
    }
    let mut out = text.to_owned();
    for (at, s) in inserts.into_iter().rev() {
        out.insert_str(at, &s);
    }
    Ok(FileExtension { text: out, classes })
}

/// The new rows for one table, and notes on how they were made.
fn plan_rows(
    spans: &[std::ops::Range<usize>],
    text: &str,
    to: u8,
) -> Result<(Vec<Row>, Vec<String>)> {
    let rows: Vec<Row> = spans
        .iter()
        .map(|s| parse_row(&text[s.clone()]))
        .collect::<Result<_>>()?;
    let mut notes = Vec::new();
    let Some(last) = rows.iter().max_by_key(|r| r.level) else {
        bail!("no rows");
    };
    if last.level >= to {
        return Ok((Vec::new(), notes));
    }
    if rows.last().map(|r| r.level) != Some(last.level) {
        bail!("the highest level is not the last row; rows are added after the last one");
    }
    let Some(prev) = rows.iter().find(|r| r.level + 1 == last.level) else {
        bail!(
            "no row for level {} to take the last step from",
            last.level.saturating_sub(1)
        );
    };
    let before = rows
        .iter()
        .find(|r| last.level >= 2 && r.level + 2 == last.level);
    let mut steps = Vec::new();
    for (key, value) in &last.stats {
        let p = lookup(prev, key).unwrap_or(*value);
        let step = value - p;
        if let Some(b) = before.and_then(|b| lookup(b, key))
            && p - b != step
        {
            notes.push(format!(
                "{key} is not linear at the top (+{} then +{step}); extended by the last step",
                p - b
            ));
        }
        if step < 0 {
            notes.push(format!(
                "{key} falls by {} a level; held at 0 at worst",
                -step
            ));
        }
        steps.push((key.clone(), *value, step));
    }
    let new = (last.level + 1..=to)
        .map(|level| {
            let k = i64::from(level - last.level);
            Row {
                level,
                stats: steps
                    .iter()
                    .map(|(key, v, step)| (key.clone(), (v + step * k).max(0)))
                    .collect(),
            }
        })
        .collect();
    Ok((new, notes))
}

fn lookup(row: &Row, key: &str) -> Option<i64> {
    row.stats.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
}

/// One row's JSON, with its stats kept in file order.
fn parse_row(text: &str) -> Result<Row> {
    let row: Ordered = serde_json::from_str(text)?;
    let extra: Vec<&String> = row
        .0
        .iter()
        .map(|(k, _)| k)
        .filter(|k| *k != "level" && *k != "stats")
        .collect();
    if !extra.is_empty() {
        bail!("a row has fields besides `level` and `stats`: {extra:?}");
    }
    let level = row
        .0
        .iter()
        .find(|(k, _)| k == "level")
        .and_then(|(_, v)| v.as_u64())
        .and_then(|v| u8::try_from(v).ok())
        .context("a row without a `level`")?;
    // `Value` sorts an object's keys: read `stats` from the row's own text.
    let stats_start = text.find("\"stats\"").context("a row without `stats`")?;
    let brace = stats_start
        + text[stats_start..]
            .find('{')
            .context("`stats` is not an object")?;
    let end = matching(text, brace)?;
    let ordered: Ordered = serde_json::from_str(&text[brace..=end])?;
    let stats = ordered
        .0
        .into_iter()
        .map(|(k, v)| {
            v.as_i64()
                .map(|n| (k.clone(), n))
                .with_context(|| format!("stat `{k}` is not an integer"))
        })
        .collect::<Result<_>>()?;
    Ok(Row { level, stats })
}

fn render_row(row: &Row, indent: &str, unit: usize) -> String {
    let i1 = format!("{indent}{}", " ".repeat(unit));
    let i2 = format!("{i1}{}", " ".repeat(unit));
    let stats: Vec<String> = row
        .stats
        .iter()
        .map(|(k, v)| format!("{i2}\"{k}\": {v}"))
        .collect();
    format!(
        "{indent}{{\n{i1}\"level\": {},\n{i1}\"stats\": {{\n{}\n{i1}}}\n{indent}}}",
        row.level,
        stats.join(",\n")
    )
}

struct Arr {
    row_spans: Vec<std::ops::Range<usize>>,
}

/// Each `"base_stats": [...]` array in the text, with its rows' spans.
fn base_stats_arrays(text: &str) -> Result<Vec<Arr>> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("\"base_stats\"") {
        let key = from + at;
        let open = key
            + text[key..]
                .find('[')
                .context("`base_stats` is not an array")?;
        let close = matching(text, open)?;
        let mut row_spans = Vec::new();
        let mut i = open + 1;
        while i < close {
            match text.as_bytes()[i] {
                b'{' => {
                    let end = matching(text, i)?;
                    row_spans.push(i..end + 1);
                    i = end + 1;
                }
                _ => i += 1,
            }
        }
        out.push(Arr { row_spans });
        from = close + 1;
    }
    Ok(out)
}

/// The index of the bracket closing the one at `open`, skipping strings.
fn matching(text: &str, open: usize) -> Result<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        if in_str {
            match (escaped, b) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'[' | b'{' => depth += 1,
            b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(i);
                }
            }
            _ => {}
        }
    }
    bail!("unbalanced brackets")
}

/// The whitespace that starts the line holding `at`.
fn line_indent(text: &str, at: usize) -> &str {
    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let line = &text[start..];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// The indentation width of the first line after `at` (the row's first key).
fn inner_indent(text: &str, at: usize) -> usize {
    let Some(nl) = text[at..].find('\n') else {
        return 0;
    };
    let line = &text[at + nl + 1..];
    line.len() - line.trim_start_matches(' ').len()
}

/// A JSON object's members in file order (`serde_json::Map` sorts them).
struct Ordered(Vec<(String, Value)>);

impl<'de> serde::Deserialize<'de> for Ordered {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Ordered;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Ordered, A::Error> {
                let mut out = Vec::new();
                while let Some((k, v)) = map.next_entry::<String, Value>()? {
                    out.push((k, v));
                }
                Ok(Ordered(out))
            }
        }
        d.deserialize_map(V)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
  "kind": "class",
  "items": [
    {
      "id": "class:x",
      "notes": "a [bracket] and a { brace } in a string",
      "base_stats": [
        {
          "level": 1,
          "stats": {
            "health": 50,
            "armor": 10,
            "crit_bp": 500
          }
        },
        {
          "level": 2,
          "stats": {
            "health": 70,
            "armor": 20,
            "crit_bp": 500
          }
        }
      ],
      "specs": []
    }
  ]
}
"#;

    // [PROG-004] the rows keep the file's key order and layout, and the
    // rest of the text is untouched.
    #[test]
    fn rows_are_inserted_as_text_in_file_order() {
        let ext = extend_file(FILE, 4).unwrap();
        let rows = &ext.classes[0].rows;
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[1].stats,
            vec![
                ("health".to_owned(), 110),
                ("armor".to_owned(), 40),
                ("crit_bp".to_owned(), 500)
            ]
        );
        let row3 = r#"        },
        {
          "level": 3,
          "stats": {
            "health": 90,
            "armor": 30,
            "crit_bp": 500
          }
        },"#;
        assert!(ext.text.contains(row3), "{}", ext.text);
        let parsed: Value = serde_json::from_str(&ext.text).unwrap();
        assert_eq!(
            parsed["items"][0]["base_stats"].as_array().unwrap().len(),
            4
        );
        assert!(
            ext.text
                .ends_with("      ],\n      \"specs\": []\n    }\n  ]\n}\n")
        );
        assert_eq!(extend_file(FILE, 2).unwrap().text, FILE);
    }
}
