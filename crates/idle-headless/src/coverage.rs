//! `coverage-tags`: which spec requirement tags no test refers to. Implements
//! spec 12 §3.7 ([TEST-002], [TEST-060], [TEST-061]).
//!
//! Spec tags are every `[PREFIX-NNN]` in `<specs>/*.md`. A tag is out of the
//! count when `*(withdrawn)*` follows it on the same line, and accepted as
//! later work when `*(deferred: Phase N ...)*` does. A reference is the same
//! form in test code only: `.rs` files under a `tests` or `benches` directory,
//! `#[cfg(test)]` modules inline or in their own file, and the `lint-repo` and
//! `lint-fence` recipes of the justfile ([TEST-061]). A mention in other code
//! covers nothing, but a tag no spec has is reported wherever it appears.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};

use crate::EXIT_USAGE;

const EXIT_GAPS: u8 = 1;

/// The prefixes the check requires: the seven of the Phase 1 exit criterion,
/// and `ARCH` and `PRES` since task 4.9.2. A gap in any other prefix is listed
/// but does not fail the check.
const REQUIRED: &[&str] = &[
    "SIM", "COMBAT", "ABIL", "RUN", "GUILD", "PROG", "SAVE", "ARCH", "PRES",
];

/// A spec tag's standing, from the markers on the lines that name it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Standing {
    Active,
    Deferred(String),
    Withdrawn,
}

#[derive(Clone, Debug)]
struct SpecTag {
    /// Where the tag first appears, as `file:line`.
    site: String,
    standing: Standing,
}

/// Every `[PREFIX-NNN]` on a line, with its end offset, per the §3.7 pattern
/// `\[[A-Z0-9]+-[0-9]{3}\]`. The result holds the tag without brackets.
fn tags_in(line: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    for (open, _) in line.match_indices('[') {
        let rest = &line[open + 1..];
        let Some(close) = rest.find(']') else {
            continue;
        };
        let Some((prefix, number)) = rest[..close].split_once('-') else {
            continue;
        };
        let prefix_ok = !prefix.is_empty()
            && prefix
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
        if prefix_ok && number.len() == 3 && number.bytes().all(|b| b.is_ascii_digit()) {
            found.push((open + close + 2, &rest[..close]));
        }
    }
    found
}

/// A `*(withdrawn)*` or `*(deferred: ...)*` marker on `line` binds to the tag
/// right before it. Returns the (tag, standing) pairs; a marker with no tag
/// before it on the line is prose. A deferral must name its phase.
fn markers_in<'a>(line: &'a str, tags: &[(usize, &'a str)]) -> Result<Vec<(&'a str, Standing)>> {
    let before = |at: usize| tags.iter().rev().find(|(end, _)| *end <= at).map(|t| t.1);
    let mut found = Vec::new();
    for (at, _) in line.match_indices("*(withdrawn)*") {
        if let Some(tag) = before(at) {
            found.push((tag, Standing::Withdrawn));
        }
    }
    for (at, marker) in line.match_indices("*(deferred:") {
        let Some(tag) = before(at) else {
            continue;
        };
        let body = line[at + marker.len()..]
            .split(")*")
            .next()
            .unwrap_or_default()
            .trim();
        let number = body.strip_prefix("Phase ").unwrap_or_default();
        if !number.starts_with(|c: char| c.is_ascii_digit()) {
            bail!("[{tag}] is deferred without a phase: `{body}` (want `Phase N`)");
        }
        found.push((tag, Standing::Deferred(body.to_owned())));
    }
    Ok(found)
}

fn read_specs(dir: &Path) -> Result<BTreeMap<String, SpecTag>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("reading specs at {}", dir.display()))?
        .map(|e| Ok(e?.path()))
        .collect::<Result<_>>()?;
    files.retain(|p| p.extension().is_some_and(|e| e == "md"));
    files.sort();
    if files.is_empty() {
        bail!("no specs (*.md) in {}", dir.display());
    }
    let mut specs: BTreeMap<String, SpecTag> = BTreeMap::new();
    for file in files {
        let text = std::fs::read_to_string(&file)
            .with_context(|| format!("reading {}", file.display()))?;
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        for (index, line) in text.lines().enumerate() {
            let site = format!("{name}:{}", index + 1);
            let tags = tags_in(line);
            for (_, tag) in &tags {
                specs.entry((*tag).to_owned()).or_insert_with(|| SpecTag {
                    site: site.clone(),
                    standing: Standing::Active,
                });
            }
            let markers = markers_in(line, &tags).with_context(|| site.clone())?;
            for (tag, standing) in markers {
                if let Some(entry) = specs.get_mut(tag) {
                    entry.standing = standing;
                }
            }
        }
    }
    Ok(specs)
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The module a `mod NAME;` line declares, if it is one.
fn mod_decl(line: &str) -> Option<&str> {
    let line = line.trim();
    let line = line.strip_prefix("pub(crate) ").unwrap_or(line);
    let line = line.strip_prefix("pub ").unwrap_or(line);
    line.strip_prefix("mod ")?.strip_suffix(';')
}

/// The file `mod name;` in `file` loads: beside a `mod.rs`, `lib.rs` or
/// `main.rs`, under a directory named for any other file.
fn module_file(file: &Path, name: &str) -> PathBuf {
    let dir = file.parent().unwrap_or(Path::new(""));
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let base = if matches!(&*stem, "mod" | "lib" | "main") {
        dir.to_path_buf()
    } else {
        dir.join(&*stem)
    };
    let flat = base.join(format!("{name}.rs"));
    if flat.exists() {
        flat
    } else {
        base.join(name).join("mod.rs")
    }
}

/// What the `#[cfg(test)]` modules of a source file are: line ranges of the
/// inline ones (rustfmt closes a module at its own indent) and the paths of
/// those in their own file.
fn test_modules(file: &Path, lines: &[&str]) -> (Vec<(usize, usize)>, Vec<PathBuf>) {
    let (mut ranges, mut files) = (Vec::new(), Vec::new());
    for (at, line) in lines.iter().enumerate() {
        if line.trim() != "#[cfg(test)]" {
            continue;
        }
        let mut path_attr = None;
        let mut next = at + 1;
        while let Some(attr) = lines
            .get(next)
            .map(|l| l.trim())
            .filter(|l| l.starts_with("#["))
        {
            if let Some(value) = attr.strip_prefix("#[path = \"") {
                path_attr = value.strip_suffix("\"]");
            }
            next += 1;
        }
        let Some(item) = lines.get(next) else {
            continue;
        };
        if let Some(name) = mod_decl(item) {
            files.push(match path_attr {
                Some(path) => file.parent().unwrap_or(Path::new("")).join(path),
                None => module_file(file, name),
            });
        } else if item.trim_start().starts_with("mod ") && item.trim_end().ends_with('{') {
            let close = format!("{}}}", " ".repeat(indent(item)));
            let end = lines[next..]
                .iter()
                .position(|l| l.trim_end() == close)
                .map_or(lines.len(), |n| next + n);
            ranges.push((next, end));
        }
    }
    (ranges, files)
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err).with_context(|| format!("reading {}", dir.display())),
    };
    for entry in entries {
        let path = entry?.path();
        if path.is_dir() {
            if path.file_name().is_none_or(|n| n != "target") {
                rust_files(&path, out)?;
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// The justfile's checks that stand in for a test ([TEST-061]): each recipe
/// with the comment block above it.
fn justfile_checks(text: &str) -> Vec<(usize, &str)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found = Vec::new();
    for block in lines
        .iter()
        .enumerate()
        .collect::<Vec<_>>()
        .split(|(_, l)| l.trim().is_empty())
    {
        let is_check = block
            .iter()
            .any(|(_, l)| l.starts_with("lint-repo:") || l.starts_with("lint-fence:"));
        if is_check {
            found.extend(block.iter().map(|(i, l)| (*i, **l)));
        }
    }
    found
}

/// Tags in test code (tag to first site) and every tag in scanned code at all.
struct Refs {
    tested: BTreeMap<String, String>,
    anywhere: BTreeMap<String, String>,
}

fn read_refs(repo: &Path) -> Result<Refs> {
    let mut refs = Refs {
        tested: BTreeMap::new(),
        anywhere: BTreeMap::new(),
    };
    let mut files = Vec::new();
    for dir in ["crates", "tests", "tools"] {
        rust_files(&repo.join(dir), &mut files)?;
    }
    files.sort();
    let texts = files
        .iter()
        .map(|f| std::fs::read_to_string(f).with_context(|| format!("reading {}", f.display())))
        .collect::<Result<Vec<_>>>()?;
    // The test modules in their own files first, as any file may name them.
    let mut test_files: BTreeSet<PathBuf> = files
        .iter()
        .filter(|f| {
            let inner = f.strip_prefix(repo).unwrap_or(f);
            inner.iter().any(|c| c == "tests" || c == "benches")
        })
        .cloned()
        .collect();
    let mut inline = BTreeMap::new();
    for (file, text) in files.iter().zip(&texts) {
        let lines: Vec<&str> = text.lines().collect();
        let (ranges, modules) = test_modules(file, &lines);
        inline.insert(file.clone(), ranges);
        test_files.extend(modules);
    }
    // A module a test module declares is test code too.
    loop {
        let before = test_files.len();
        for (file, text) in files.iter().zip(&texts) {
            if test_files.contains(file) {
                let declared: Vec<_> = text
                    .lines()
                    .filter_map(mod_decl)
                    .map(|name| module_file(file, name))
                    .collect();
                test_files.extend(declared);
            }
        }
        if test_files.len() == before {
            break;
        }
    }
    for (file, text) in files.iter().zip(&texts) {
        let shown = file
            .strip_prefix(repo)
            .unwrap_or(file)
            .display()
            .to_string();
        let whole = test_files.contains(file);
        let ranges = &inline[file];
        for (at, line) in text.lines().enumerate() {
            for (_, tag) in tags_in(line) {
                let site = format!("{shown}:{}", at + 1);
                refs.anywhere
                    .entry(tag.to_owned())
                    .or_insert_with(|| site.clone());
                if whole || ranges.iter().any(|(from, to)| (*from..=*to).contains(&at)) {
                    refs.tested.entry(tag.to_owned()).or_insert(site);
                }
            }
        }
    }
    let just = repo.join("justfile");
    if just.exists() {
        let text = std::fs::read_to_string(&just).context("reading the justfile")?;
        for (at, line) in text.lines().enumerate() {
            for (_, tag) in tags_in(line) {
                refs.anywhere
                    .entry(tag.to_owned())
                    .or_insert_with(|| format!("justfile:{}", at + 1));
            }
        }
        for (at, line) in justfile_checks(&text) {
            for (_, tag) in tags_in(line) {
                refs.tested
                    .entry(tag.to_owned())
                    .or_insert_with(|| format!("justfile:{}", at + 1));
            }
        }
    }
    Ok(refs)
}

fn prefix(tag: &str) -> &str {
    tag.split('-').next().unwrap_or(tag)
}

/// Prints the report; returns whether the check passes.
fn report(specs: &BTreeMap<String, SpecTag>, refs: &Refs) -> bool {
    #[derive(Default)]
    struct Row {
        tested: u32,
        deferred: u32,
        gaps: u32,
    }
    let mut rows: BTreeMap<&str, Row> = BTreeMap::new();
    let (mut gaps, mut other_gaps, mut deferred, mut stale) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (tag, spec) in specs {
        if spec.standing == Standing::Withdrawn {
            continue;
        }
        let row = rows.entry(prefix(tag)).or_default();
        let required = REQUIRED.contains(&prefix(tag));
        match (&spec.standing, refs.tested.contains_key(tag)) {
            (Standing::Deferred(why), test) => {
                row.deferred += 1;
                deferred.push(format!("  [{tag}] {} ({why})", spec.site));
                if test {
                    stale.push(format!("  [{tag}] {}", refs.tested[tag]));
                }
            }
            (_, true) => row.tested += 1,
            (_, false) => {
                row.gaps += 1;
                let line = format!("  [{tag}] {}", spec.site);
                if required { &mut gaps } else { &mut other_gaps }.push(line);
            }
        }
    }
    let unknown: Vec<String> = refs
        .anywhere
        .iter()
        .filter(|(tag, _)| {
            specs
                .get(*tag)
                .is_none_or(|s| s.standing == Standing::Withdrawn)
        })
        .map(|(tag, site)| format!("  [{tag}] {site}"))
        .collect();

    let section = |title: &str, items: &[String]| {
        if !items.is_empty() {
            println!("{title} ({}):", items.len());
            println!("{}", items.join("\n"));
        }
    };
    section("deferred in the spec", &deferred);
    section("deferred, with a test on the part that exists", &stale);
    section("no test, not required by the check", &other_gaps);
    section("GAPS: no test, not deferred", &gaps);
    section("UNKNOWN: code names a tag no spec has", &unknown);
    println!("prefix  tags  tested  deferred  gaps  covered");
    let (mut total_tags, mut total_gaps) = (0, 0);
    for (name, row) in &rows {
        let tags = row.tested + row.deferred + row.gaps;
        let required = if REQUIRED.contains(name) {
            ""
        } else {
            "  (not required)"
        };
        println!(
            "{name:<7} {tags:>4}  {:>6}  {:>8}  {:>4}  {:>6}%{required}",
            row.tested,
            row.deferred,
            row.gaps,
            (row.tested + row.deferred) * 100 / tags.max(1),
        );
        if REQUIRED.contains(name) {
            total_tags += tags;
            total_gaps += row.gaps;
        }
    }
    println!(
        "coverage-tags: {total_tags} required tags, {total_gaps} gaps, {} unknown",
        unknown.len()
    );
    gaps.is_empty() && unknown.is_empty()
}

/// `coverage-tags [--specs DIR] [--repo DIR]`: exit 0 clean, 1 gaps or unknown
/// tags, 2 bad usage or unreadable specs.
pub(crate) fn coverage_tags(args: &[String]) -> ExitCode {
    let mut specs_dir = PathBuf::from("../planning/specs");
    let mut repo = PathBuf::from(".");
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let target = match flag.as_str() {
            "--specs" => &mut specs_dir,
            "--repo" => &mut repo,
            _ => {
                eprintln!("coverage-tags: expected `[--specs DIR] [--repo DIR]`, got `{flag}`");
                return ExitCode::from(EXIT_USAGE);
            }
        };
        let Some(value) = rest.next() else {
            eprintln!("coverage-tags: {flag} needs a directory");
            return ExitCode::from(EXIT_USAGE);
        };
        *target = PathBuf::from(value);
    }
    let read = read_specs(&specs_dir).and_then(|specs| Ok((specs, read_refs(&repo)?)));
    match read {
        Ok((specs, refs)) => {
            if report(&specs, &refs) {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(EXIT_GAPS)
            }
        }
        Err(err) => {
            eprintln!("coverage-tags: {err:#}");
            ExitCode::from(EXIT_USAGE)
        }
    }
}
