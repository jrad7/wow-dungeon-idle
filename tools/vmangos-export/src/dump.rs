//! Reads the listed tables out of a `mysqldump` file, with no database server.
//! Implements spec 09 §6. The format it expects is in SOURCE.md: extended
//! `INSERT INTO` statements, one per line, and strings with backslash escapes.
//! Anything else in a listed table is an error, so a changed dump cannot lose
//! rows quietly.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail, ensure};

use crate::decimal;
use crate::source::{PatchFilter, TARGET_BUILD, TARGET_PATCH, TableSpec};

/// One value as the dump wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Null,
    Text(String),
    /// A plain decimal, kept as source text until a reader asks for an integer.
    Number(String),
    /// A float with an exponent (`spell_template`'s `-1e17`). It parses so that a column nobody
    /// reads cannot stop an export; no reader accepts it, since integers are all we take.
    Scientific(String),
}

/// A table after the patch filter, with rows in dump order, except that
/// [`PatchFilter::HighestPatch`] tables are in key order.
#[derive(Debug)]
pub struct Table {
    pub name: String,
    columns: BTreeMap<String, usize>,
    rows: Vec<Vec<Value>>,
    /// Rows in the dump, before the patch filter.
    pub rows_read: usize,
}

/// One row, read by column name. An unknown column is an error, so a misspelled
/// name cannot read as NULL.
#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    table: &'a Table,
    values: &'a [Value],
}

impl Table {
    fn new(name: &str, columns: Vec<String>) -> Self {
        Self {
            name: name.to_owned(),
            columns: columns
                .into_iter()
                .enumerate()
                .map(|(i, c)| (c, i))
                .collect(),
            rows: Vec::new(),
            rows_read: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.rows.iter().map(|values| Row {
            table: self,
            values,
        })
    }

    fn column(&self, name: &str) -> Result<usize> {
        self.columns
            .get(name)
            .copied()
            .ok_or_else(|| anyhow!("table `{}` has no column `{name}`", self.name))
    }

    /// The row's integer in `column`, for the filter.
    fn int_at(&self, values: &[Value], column: &str) -> Result<i64> {
        Row {
            table: self,
            values,
        }
        .int(column)
    }
}

impl<'a> Row<'a> {
    pub fn value(&self, column: &str) -> Result<&'a Value> {
        Ok(&self.values[self.table.column(column)?])
    }

    fn number(&self, column: &str) -> Result<&'a str> {
        match self.value(column)? {
            Value::Number(text) => Ok(text),
            other => bail!(
                "`{}`.`{column}` is not a number: {other:?}",
                self.table.name
            ),
        }
    }

    pub fn int(&self, column: &str) -> Result<i64> {
        decimal::integer(self.number(column)?)
            .with_context(|| format!("`{}`.`{column}`", self.table.name))
    }

    /// The column's decimal × 10^`places`, see [`decimal::scaled`].
    pub fn scaled(&self, column: &str, places: usize) -> Result<i64> {
        decimal::scaled(self.number(column)?, places)
            .with_context(|| format!("`{}`.`{column}`", self.table.name))
    }

    /// The column's number exactly as the dump printed it.
    pub fn number_text(&self, column: &str) -> Result<&'a str> {
        self.number(column)
    }

    /// The column's string; NULL reads as absent.
    pub fn text(&self, column: &str) -> Result<Option<&'a str>> {
        match self.value(column)? {
            Value::Text(text) => Ok(Some(text)),
            Value::Null => Ok(None),
            Value::Number(text) | Value::Scientific(text) => {
                bail!("`{}`.`{column}` is not a string: {text}", self.table.name)
            }
        }
    }
}

/// The filtered tables of one dump.
#[derive(Debug)]
pub struct Dump {
    tables: BTreeMap<String, Table>,
}

impl Dump {
    pub fn table(&self, name: &str) -> Result<&Table> {
        self.tables
            .get(name)
            .ok_or_else(|| anyhow!("table `{name}` was not read from the dump"))
    }

    pub fn tables(&self) -> impl Iterator<Item = &Table> {
        self.tables.values()
    }

    pub fn read_file(path: &Path, specs: &[TableSpec]) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading dump {}", path.display()))?;
        Self::parse(&text, specs).with_context(|| format!("in dump {}", path.display()))
    }

    /// Reads every table in `specs`. Each must have a `CREATE TABLE` before its
    /// rows; other tables are skipped without looking inside them.
    pub fn parse(text: &str, specs: &[TableSpec]) -> Result<Self> {
        let spec_of = |name: &str| specs.iter().find(|s| s.name == name);
        let mut tables: BTreeMap<String, Table> = BTreeMap::new();
        let mut lines = text.lines().enumerate();
        while let Some((index, line)) = lines.next() {
            let line_no = index + 1;
            if let Some(rest) = line.strip_prefix("CREATE TABLE `") {
                let name = rest.split('`').next().unwrap_or_default();
                let Some(spec) = spec_of(name) else { continue };
                let mut columns = Vec::new();
                loop {
                    let (_, column) = lines
                        .next()
                        .ok_or_else(|| anyhow!("line {line_no}: `{name}` definition never ends"))?;
                    if column.starts_with(')') {
                        break;
                    }
                    if let Some(rest) = column.strip_prefix("  `") {
                        columns.push(rest.split('`').next().unwrap_or_default().to_owned());
                    }
                }
                let table = Table::new(name, columns);
                check_filter_columns(&table, spec.filter)?;
                if tables.insert(name.to_owned(), table).is_some() {
                    bail!("line {line_no}: `{name}` is defined twice");
                }
            } else if let Some(rest) = line.strip_prefix("INSERT INTO `") {
                let Some((name, values)) = rest.split_once('`') else {
                    bail!("line {line_no}: malformed INSERT");
                };
                if spec_of(name).is_none() {
                    continue;
                }
                let table = tables.get_mut(name).ok_or_else(|| {
                    anyhow!("line {line_no}: rows for `{name}` before its CREATE")
                })?;
                parse_insert(values, table)
                    .with_context(|| format!("line {line_no}, table `{name}`"))?;
            } else if adds_rows(line) {
                // Any table: its name might not be written the way a listed one is.
                bail!("line {line_no}: rows in a form this reader was not checked against");
            }
        }
        for spec in specs {
            let table = tables
                .get_mut(spec.name)
                .ok_or_else(|| anyhow!("table `{}` is not in the dump", spec.name))?;
            table.rows_read = table.rows.len();
            ensure!(table.rows_read > 0, "table `{}` has no rows", spec.name);
            apply_filter(table, spec.filter)?;
        }
        Ok(Self { tables })
    }
}

/// True for a statement that adds rows, however it is spelled.
fn adds_rows(line: &str) -> bool {
    let verb = line.split_ascii_whitespace().next().unwrap_or_default();
    verb.eq_ignore_ascii_case("INSERT") || verb.eq_ignore_ascii_case("REPLACE")
}

fn check_filter_columns(table: &Table, filter: PatchFilter) -> Result<()> {
    match filter {
        PatchFilter::None => {}
        PatchFilter::HighestPatch { key } => {
            table.column(key)?;
            table.column("patch")?;
        }
        PatchFilter::HighestBuild { key } => {
            table.column(key)?;
            table.column("build")?;
        }
        PatchFilter::PatchRange => {
            table.column("patch_min")?;
            table.column("patch_max")?;
        }
    }
    Ok(())
}

/// [CONTENT-030]: a dump gives one result. Only the highest-version tables are
/// independent of row order; the others keep the dump's.
fn apply_filter(table: &mut Table, filter: PatchFilter) -> Result<()> {
    let rows = std::mem::take(&mut table.rows);
    let mut kept = Vec::with_capacity(rows.len());
    match filter {
        PatchFilter::None => kept = rows,
        PatchFilter::PatchRange => {
            for row in rows {
                let min = table.int_at(&row, "patch_min")?;
                let max = table.int_at(&row, "patch_max")?;
                if min <= TARGET_PATCH && TARGET_PATCH <= max {
                    kept.push(row);
                }
            }
        }
        PatchFilter::HighestPatch { key } => {
            kept = highest_version(table, rows, key, "patch", TARGET_PATCH)?;
        }
        PatchFilter::HighestBuild { key } => {
            kept = highest_version(table, rows, key, "build", TARGET_BUILD)?;
        }
    }
    table.rows = kept;
    Ok(())
}

/// Each `key`'s row with the highest `version` not above `target`, in `key` order.
fn highest_version(
    table: &Table,
    rows: Vec<Vec<Value>>,
    key: &str,
    version: &str,
    target: i64,
) -> Result<Vec<Vec<Value>>> {
    let mut versions: BTreeMap<(i64, i64), Vec<Value>> = BTreeMap::new();
    for row in rows {
        let at = table.int_at(&row, version)?;
        if at > target {
            continue;
        }
        let entry = table.int_at(&row, key)?;
        ensure!(
            versions.insert((entry, at), row).is_none(),
            "`{}` has two rows for ({entry}, {at})",
            table.name
        );
    }
    // Ascending, so each entry ends on its highest version.
    let mut best = BTreeMap::new();
    for ((entry, _), row) in versions {
        best.insert(entry, row);
    }
    Ok(best.into_values().collect())
}

/// Parses ` VALUES (...),(...);` into `table`.
fn parse_insert(statement: &str, table: &mut Table) -> Result<()> {
    let body = statement
        .strip_prefix(" VALUES ")
        .ok_or_else(|| anyhow!("expected ` VALUES `, as written without a column list"))?;
    let mut cursor = Cursor { text: body, at: 0 };
    loop {
        cursor.expect(b'(')?;
        let mut row = Vec::with_capacity(table.columns.len());
        loop {
            row.push(cursor.value()?);
            match cursor.next_byte()? {
                b',' => {}
                b')' => break,
                other => bail!("unexpected {:?} at byte {}", char::from(other), cursor.at),
            }
        }
        if row.len() != table.columns.len() {
            bail!(
                "a row has {} values, the table has {} columns",
                row.len(),
                table.columns.len()
            );
        }
        table.rows.push(row);
        match cursor.next_byte()? {
            b',' => {}
            b';' => break,
            other => bail!("unexpected {:?} at byte {}", char::from(other), cursor.at),
        }
    }
    if cursor.at != body.len() {
        bail!("text after the statement's `;`");
    }
    Ok(())
}

struct Cursor<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Cursor<'a> {
    fn next_byte(&mut self) -> Result<u8> {
        let byte = *self
            .text
            .as_bytes()
            .get(self.at)
            .ok_or_else(|| anyhow!("statement ends early, at byte {}", self.at))?;
        self.at += 1;
        Ok(byte)
    }

    fn expect(&mut self, wanted: u8) -> Result<()> {
        let byte = self.next_byte()?;
        if byte != wanted {
            bail!(
                "expected {:?}, found {:?} at byte {}",
                char::from(wanted),
                char::from(byte),
                self.at
            );
        }
        Ok(())
    }

    fn value(&mut self) -> Result<Value> {
        if self.text.as_bytes().get(self.at) == Some(&b'\'') {
            self.at += 1;
            return self.string().map(Value::Text);
        }
        let rest = &self.text[self.at..];
        let end = rest
            .find([',', ')'])
            .ok_or_else(|| anyhow!("statement ends inside a value, at byte {}", self.at))?;
        self.at += end;
        Ok(match &rest[..end] {
            "NULL" => Value::Null,
            token if decimal::is_plain(token) => Value::Number(token.to_owned()),
            token if decimal::is_scientific(token) => Value::Scientific(token.to_owned()),
            token => bail!("unquoted value {token:?} is neither NULL nor a number"),
        })
    }

    /// The opening quote is already consumed. Escapes are the ones `mysqldump`
    /// writes; another one means a format this reader was not checked against.
    fn string(&mut self) -> Result<String> {
        let mut out = String::new();
        loop {
            let rest = &self.text[self.at..];
            let stop = rest
                .find(['\'', '\\'])
                .ok_or_else(|| anyhow!("unterminated string starting near byte {}", self.at))?;
            out.push_str(&rest[..stop]);
            self.at += stop;
            match self.next_byte()? {
                b'\\' => out.push(match self.next_byte()? {
                    b'\\' => '\\',
                    b'\'' => '\'',
                    b'"' => '"',
                    b'n' => '\n',
                    b'r' => '\r',
                    b't' => '\t',
                    b'0' => '\0',
                    b'b' => '\u{8}',
                    b'Z' => '\u{1a}',
                    other => bail!("unknown string escape \\{}", char::from(other)),
                }),
                _ if self.text.as_bytes().get(self.at) == Some(&b'\'') => {
                    self.at += 1;
                    out.push('\'');
                }
                _ => return Ok(out),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THINGS: &[TableSpec] = &[TableSpec {
        name: "things",
        filter: PatchFilter::None,
    }];

    fn things(rows: &str) -> Result<Dump> {
        let text = format!(
            "CREATE TABLE `things` (\n  `a` int,\n  `b` text,\n  KEY `k` (`a`)\n) ENGINE=x;\n\
             INSERT INTO `things` VALUES {rows};\n"
        );
        Dump::parse(&text, THINGS)
    }

    #[test]
    fn strings_keep_every_escape_and_structural_character() {
        let dump = things(r#"(1,'it\'s, (a) \\ "q" \"x\" \n\t\r\0\b\Z ok''d;')"#).unwrap();
        let table = dump.table("things").unwrap();
        let row = table.rows().next().unwrap();
        assert_eq!(
            row.text("b").unwrap(),
            Some("it's, (a) \\ \"q\" \"x\" \n\t\r\0\u{8}\u{1a} ok'd;")
        );
    }

    #[test]
    fn null_negative_and_decimal_values_are_told_apart() {
        let dump = things("(-3,NULL),(2.50,'')").unwrap();
        let table = dump.table("things").unwrap();
        let rows: Vec<_> = table.rows().collect();
        assert_eq!(rows[0].int("a").unwrap(), -3);
        assert_eq!(rows[0].text("b").unwrap(), None);
        assert_eq!(rows[1].scaled("a", 2).unwrap(), 250);
        assert_eq!(rows[1].number_text("a").unwrap(), "2.50");
        assert_eq!(rows[1].text("b").unwrap(), Some(""));
    }

    #[test]
    fn an_unknown_column_is_an_error_not_a_null() {
        let dump = things("(1,'x')").unwrap();
        let table = dump.table("things").unwrap();
        assert!(table.rows().next().unwrap().value("c").is_err());
    }

    #[test]
    fn malformed_rows_are_errors() {
        for bad in [
            "(1)",
            "(1,'x',2)",
            "(1,'x'",
            "(1,'x)",
            r"(1,'\q')",
            "(1,'x') (2,'y')",
        ] {
            assert!(things(bad).is_err(), "{bad} should not parse");
        }
        let trailing = "CREATE TABLE `things` (\n  `a` int\n) x;\n\
                        INSERT INTO `things` VALUES (1); junk\n";
        assert!(Dump::parse(trailing, THINGS).is_err());
    }

    #[test]
    fn a_listed_table_must_be_defined_before_its_rows() {
        assert!(Dump::parse("", THINGS).is_err());
        assert!(Dump::parse("INSERT INTO `things` VALUES (1);\n", THINGS).is_err());
    }

    #[test]
    fn an_insert_with_a_column_list_is_refused() {
        let text = "CREATE TABLE `things` (\n  `a` int\n) x;\n\
                    INSERT INTO `things` (`a`) VALUES (1);\n";
        assert!(Dump::parse(text, THINGS).is_err());
    }

    #[test]
    fn other_tables_are_skipped_unread() {
        let text = "CREATE TABLE `other` (\n  `a` int\n) x;\n\
                    INSERT INTO `other` VALUES (this is not parsed;\n\
                    CREATE TABLE `things` (\n  `a` int\n) x;\n\
                    INSERT INTO `things` VALUES (1),(2);\n\
                    INSERT INTO `things` VALUES (3);\n";
        let dump = Dump::parse(text, THINGS).unwrap();
        assert_eq!(dump.table("things").unwrap().len(), 3);
        assert!(dump.table("other").is_err());
    }

    #[test]
    fn a_filter_column_missing_from_the_definition_is_an_error() {
        let spec = [TableSpec {
            name: "things",
            filter: PatchFilter::PatchRange,
        }];
        assert!(Dump::parse("CREATE TABLE `things` (\n  `a` int\n) x;\n", &spec).is_err());
    }

    // The rows would otherwise vanish with no error, leaving the table short.
    #[test]
    fn any_other_form_of_insert_is_an_error() {
        for statement in [
            "REPLACE INTO `things` VALUES (1,'x');",
            "INSERT IGNORE INTO `things` VALUES (1,'x');",
            "insert into `things` values (1,'x');",
            "INSERT  INTO `things` VALUES (1,'x');",
            "INSERT INTO things VALUES (1,'x');",
        ] {
            let text = format!(
                "CREATE TABLE `things` (\n  `a` int,\n  `b` text\n) x;\n\
                 INSERT INTO `things` VALUES (2,'y');\n{statement}\n"
            );
            assert!(Dump::parse(&text, THINGS).is_err(), "{statement}");
        }
    }

    #[test]
    fn a_listed_table_with_no_rows_is_an_error() {
        let text = "CREATE TABLE `things` (\n  `a` int\n) x;\n";
        assert!(Dump::parse(text, THINGS).is_err());
    }

    #[test]
    fn an_unquoted_value_must_be_null_or_a_number() {
        for bad in [
            "(1,junk)",
            "(0xFF,'x')",
            "(1e,'x')",
            "(e5,'x')",
            "(1e5e5,'x')",
            "(,'x')",
            "(1, 'x')",
        ] {
            assert!(things(bad).is_err(), "{bad} should not parse");
        }
    }

    // A float in a column nobody reads does not stop an export, and no reader takes one.
    #[test]
    fn a_float_with_an_exponent_parses_and_cannot_be_read() {
        let dump = things("(-1e17,'x'),(2.5E+3,'y')").unwrap();
        let table = dump.table("things").unwrap();
        assert_eq!(table.len(), 2);
        for row in table.rows() {
            assert!(row.int("a").is_err());
            assert!(row.scaled("a", 2).is_err());
            assert!(row.number_text("a").is_err());
            assert!(row.text("a").is_err());
        }
    }

    // [CONTENT-030] the same rows give the same answer in any order.
    #[test]
    fn highest_patch_refuses_a_duplicate_version() {
        let spec = [TableSpec {
            name: "things",
            filter: PatchFilter::HighestPatch { key: "entry" },
        }];
        for rows in [
            "(1,3),(1,3)",
            "(1,3),(1,3),(1,5)",
            "(1,3),(1,5),(1,3)",
            "(1,5),(1,3),(1,3)",
        ] {
            let text = format!(
                "CREATE TABLE `things` (\n  `entry` int,\n  `patch` int\n) x;\n\
                 INSERT INTO `things` VALUES {rows};\n"
            );
            assert!(Dump::parse(&text, &spec).is_err(), "{rows}");
        }
    }

    // [CONTENT-030] `spell_template`: the row 1.12.1's client has, in any order.
    #[test]
    fn highest_build_stops_at_the_clients_build() {
        let spec = [TableSpec {
            name: "things",
            filter: PatchFilter::HighestBuild { key: "entry" },
        }];
        let kept = |rows: &str| {
            let text = format!(
                "CREATE TABLE `things` (\n  `entry` int,\n  `build` int\n) x;\n\
                 INSERT INTO `things` VALUES {rows};\n"
            );
            let dump = Dump::parse(&text, &spec).unwrap();
            let table = dump.table("things").unwrap();
            table
                .rows()
                .map(|r| (r.int("entry").unwrap(), r.int("build").unwrap()))
                .collect::<Vec<_>>()
        };
        let wanted = [(1, 5875), (2, 4222)];
        assert_eq!(kept("(1,4222),(1,5875),(1,5876),(2,4222)"), wanted);
        assert_eq!(kept("(2,4222),(1,5876),(1,5875),(1,4222)"), wanted);
    }

    // [CONTENT-030]
    #[test]
    fn highest_patch_picks_the_same_rows_in_any_order() {
        let spec = [TableSpec {
            name: "things",
            filter: PatchFilter::HighestPatch { key: "entry" },
        }];
        let kept = |rows: &str| {
            let text = format!(
                "CREATE TABLE `things` (\n  `entry` int,\n  `patch` int\n) x;\n\
                 INSERT INTO `things` VALUES {rows};\n"
            );
            let dump = Dump::parse(&text, &spec).unwrap();
            let table = dump.table("things").unwrap();
            table
                .rows()
                .map(|r| (r.int("entry").unwrap(), r.int("patch").unwrap()))
                .collect::<Vec<_>>()
        };
        let wanted = [(1, 7), (2, 0)];
        assert_eq!(kept("(1,3),(1,7),(1,11),(2,0)"), wanted);
        assert_eq!(kept("(2,0),(1,11),(1,7),(1,3)"), wanted);
    }
}
