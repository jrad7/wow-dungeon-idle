//! What an export left out or could not take from the data. It is not content, so it
//! never goes in `generated/` ([CONTENT-031]). `main` prints it; task 2.2.7 adds the
//! file and the other stages' lists.

use std::collections::{BTreeMap, BTreeSet};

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
    }
}
