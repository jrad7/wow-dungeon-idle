//! What an export read, wrote and left out or could not take from the data (spec 09
//! §6). It is not content, so it never goes in `generated/` ([CONTENT-031]): `main`
//! writes it to the `--report` file ([`crate::output::ReportFile`]).

use std::collections::{BTreeMap, BTreeSet};

use crate::dump::Dump;
use crate::inputs::DungeonScales;
use crate::output::{Dungeon, Plan};
use crate::source::TARGET_PATCH;

/// Lines per list, each sorted, so a dump gives one report ([CONTENT-030]).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    lists: BTreeMap<&'static str, BTreeSet<String>>,
}

impl Report {
    pub fn add(&mut self, list: &'static str, line: String) {
        self.lists.entry(list).or_default().insert(line);
    }

    /// The lines of one list, empty if it has none.
    pub fn lines(&self, list: &str) -> Vec<&str> {
        self.lists
            .get(list)
            .map(|lines| lines.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    /// Each list's name and how many lines it has.
    pub fn counts(&self) -> impl Iterator<Item = (&'static str, usize)> + '_ {
        self.lists.iter().map(|(list, lines)| (*list, lines.len()))
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        for (list, lines) in &self.lists {
            out.push_str(&format!("{list} ({}):\n", lines.len()));
            for line in lines {
                out.push_str(&format!("  {line}\n"));
            }
        }
        out
    }

    /// The report file: rows read, items written per file, each dungeon's creature scale
    /// (ADR-0048 D4, unscaled ones too), each list's count, then the lists. A list with no
    /// lines is left out, so a count of 0 never appears.
    pub fn render_file(&self, dump: &Dump, plan: &Plan, scales: &DungeonScales) -> String {
        let mut out = format!("Rows read, and at patch {TARGET_PATCH}:\n");
        for table in dump.tables() {
            out.push_str(&format!(
                "  {}: {}, {}\n",
                table.name,
                table.rows_read,
                table.len()
            ));
        }
        out.push_str("Items exported:\n");
        for (path, count) in plan.counts() {
            out.push_str(&format!("  {}: {count}\n", path.display()));
        }
        out.push_str("Creature scale by dungeon, over tuning:stat_conversion:\n");
        for dungeon in Dungeon::ALL {
            out.push_str(&format!(
                "  {}: {}\n",
                dungeon.slug(),
                scales.of(dungeon).describe()
            ));
        }
        out.push_str("Left out or not mapped:\n");
        for (list, count) in self.counts() {
            out.push_str(&format!("  {list}: {count}\n"));
        }
        out.push('\n');
        out.push_str(&self.render());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [CONTENT-030]
    #[test]
    fn lists_and_lines_come_out_sorted_and_counted() {
        let mut report = Report::default();
        report.add("second", "b".to_owned());
        report.add("second", "a".to_owned());
        report.add("first", "c".to_owned());
        assert_eq!(report.render(), "first (1):\n  c\nsecond (2):\n  a\n  b\n");
        assert_eq!(report.lines("second"), ["a", "b"]);
        assert!(report.lines("third").is_empty());
        assert_eq!(
            report.counts().collect::<Vec<_>>(),
            [("first", 1), ("second", 2)]
        );
    }
}
