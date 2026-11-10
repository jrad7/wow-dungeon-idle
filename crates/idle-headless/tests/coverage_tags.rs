//! `idle-headless coverage-tags` (spec 12 §3.7, §8): over fixture trees built
//! here. The fixture tags are made at run time, so that this file, which the
//! real check scans, does not name a tag no spec has. Tag: TEST-002.

use std::path::{Path, PathBuf};
use std::process::Output;

/// `[SIM-0NN]`, a prefix the check requires.
fn sim(n: u32) -> String {
    format!("[SIM-{n:03}]")
}

struct Tree(PathBuf);

impl Tree {
    fn new(name: &str) -> Self {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("coverage_tags")
            .join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("specs")).unwrap();
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        Self(dir)
    }

    fn file(&self, path: &str, text: &str) -> &Self {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self
    }

    fn run(&self) -> Output {
        std::process::Command::new(env!("CARGO_BIN_EXE_idle-headless"))
            .arg("coverage-tags")
            .arg("--specs")
            .arg(self.0.join("specs"))
            .arg("--repo")
            .arg(self.0.join("repo"))
            .output()
            .unwrap()
    }
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A test file naming `tags`, under an integration test directory.
fn test_file(tags: &[&str]) -> String {
    format!("// {}\n#[test]\nfn t() {{}}\n", tags.join(" "))
}

// [TEST-002] Spec 12 §8's self-test: three tags, two covered, exactly one missing.
#[test]
fn three_tags_two_covered_report_one_gap() {
    let tree = Tree::new("one_gap");
    let (a, b, c) = (sim(1), sim(2), sim(3));
    tree.file(
        "specs/a.md",
        &format!("`{a}` One.\n`{b}` Two.\n`{c}` Three.\n"),
    )
    .file("repo/crates/x/tests/t.rs", &test_file(&[&a, &b]));
    let out = tree.run();
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(1), "{text}");
    assert!(
        text.contains(&format!("GAPS: no test, not deferred (1):\n  {c} a.md:3")),
        "{text}"
    );
    assert!(
        text.contains("coverage-tags: 3 required tags, 1 gaps, 0 unknown"),
        "{text}"
    );
    assert!(!text.contains(&format!("  {a} ")), "{text}");
}

// [TEST-002] A mention outside test code covers nothing; every test form counts:
// a `tests` directory, an inline `#[cfg(test)]` module up to its close, a test
// module in its own file (named by `mod`, by `#[path]`, or inside another).
#[test]
fn only_test_code_counts() {
    let tree = Tree::new("test_code");
    let tags: Vec<String> = (1..=7).map(sim).collect();
    let spec: String = tags.iter().map(|t| format!("`{t}` A rule.\n")).collect();
    tree.file("specs/a.md", &spec)
        .file("repo/crates/x/tests/t.rs", &test_file(&[&tags[0]]))
        .file(
            "repo/crates/x/src/lib.rs",
            &format!(
                "//! Not a test: {}\n#[cfg(test)]\nmod tests {{\n    // {}\n}}\n// Not a test: {}\n\
                 #[cfg(test)]\nmod own_file;\n#[cfg(test)]\n#[path = \"odd_name.rs\"]\nmod other;\n",
                tags[6], tags[1], tags[5]
            ),
        )
        .file(
            "repo/crates/x/src/own_file.rs",
            &format!("// {}\nmod inner;\n", tags[2]),
        )
        .file("repo/crates/x/src/own_file/inner.rs", &format!("// {}\n", tags[3]))
        .file("repo/crates/x/src/odd_name.rs", &format!("// {}\n", tags[4]));
    let text = stdout(&tree.run());
    assert!(text.contains("GAPS: no test, not deferred (2):"), "{text}");
    let gaps = text.split("GAPS").nth(1).unwrap();
    assert!(gaps.contains(&tags[5]) && gaps.contains(&tags[6]), "{text}");
    assert!(
        !gaps.contains(&tags[1]) && !gaps.contains(&tags[4]),
        "{text}"
    );
}

// [TEST-061] A check in the justfile's `lint-repo` recipe counts; another recipe
// does not.
#[test]
fn the_lint_repo_recipe_counts_as_a_test() {
    let tree = Tree::new("justfile");
    let (a, b) = (sim(1), sim(2));
    tree.file("specs/a.md", &format!("`{a}` One.\n`{b}` Two.\n"))
        .file(
            "repo/justfile",
            &format!("lint-repo:\n    @# {a} a check\n\n# {b} only named\nother:\n    @true\n"),
        );
    let text = stdout(&tree.run());
    assert!(
        text.contains(&format!("GAPS: no test, not deferred (1):\n  {b}")),
        "{text}"
    );
}

// [TEST-060] `*(withdrawn)*` takes the tag right before it out of the count, and
// `*(deferred: Phase N ...)*` accepts it, without touching another tag on the line.
#[test]
fn withdrawn_and_deferred_bind_to_the_tag_before_them() {
    let tree = Tree::new("markers");
    let (a, b, c, d) = (sim(1), sim(2), sim(3), sim(4));
    tree.file(
        "specs/a.md",
        &format!(
            "`{a}` *(withdrawn)* Gone, see `{c}`.\n\
             `{b}` *(deferred: Phase 4, needs the app)* Later.\n\
             `{c}` Now.\n\
             A marker with no tag before it: *(deferred: someday)* is prose.\n"
        ),
    )
    .file("repo/crates/x/tests/t.rs", &test_file(&[&c]));
    let out = tree.run();
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(0), "{text}");
    assert!(
        text.contains("coverage-tags: 2 required tags, 0 gaps, 0 unknown"),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "deferred in the spec (1):\n  {b} a.md:2 (Phase 4, needs the app)"
        )),
        "{text}"
    );

    // A test on a deferred tag is shown, for the part that exists.
    tree.file("repo/crates/x/tests/t.rs", &test_file(&[&b, &c]));
    let text = stdout(&tree.run());
    assert!(
        text.contains("deferred, with a test on the part that exists (1):"),
        "{text}"
    );

    // A test naming a withdrawn tag names a tag no spec has any more.
    tree.file("repo/crates/x/tests/t.rs", &test_file(&[&a, &c]));
    let out = tree.run();
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout(&out).contains(&format!(
        "UNKNOWN: code names a tag no spec has (1):\n  {a}"
    )));

    // A deferral has to name its phase.
    tree.file("specs/b.md", &format!("`{d}` *(deferred: later)* Soon.\n"));
    let out = tree.run();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        err.contains("b.md:1") && err.contains("without a phase"),
        "{err}"
    );
}

// [TEST-002] Unknown tags fail wherever they are, test code or not; a gap in
// any prefix fails too (every prefix is required since task 5.6.1).
#[test]
fn unknown_tags_and_gaps_in_any_prefix_fail() {
    let tree = Tree::new("unknown");
    // Built at run time, so this file covers no real tag of that prefix.
    let (a, other) = (sim(1), format!("[{}-001]", "DOM"));
    tree.file("specs/a.md", &format!("`{a}` One.\n`{other}` Later.\n"))
        .file("repo/crates/x/tests/t.rs", &test_file(&[&a]));
    let out = tree.run();
    let text = stdout(&out);
    assert_eq!(out.status.code(), Some(1), "{text}");
    assert!(
        text.contains(&format!("GAPS: no test, not deferred (1):\n  {other}")),
        "{text}"
    );
    assert!(
        text.contains("coverage-tags: 2 required tags, 1 gaps, 0 unknown"),
        "{text}"
    );

    tree.file("specs/a.md", &format!("`{a}` One.\n"));
    tree.file("repo/crates/x/src/lib.rs", &format!("//! {}\n", sim(99)));
    let out = tree.run();
    assert_eq!(out.status.code(), Some(1));
    let text = stdout(&out);
    assert!(
        text.contains(&format!(
            "UNKNOWN: code names a tag no spec has (1):\n  {}",
            sim(99)
        )),
        "{text}"
    );
}

// [TEST-002] Missing specs are an error, not an empty pass.
#[test]
fn missing_specs_are_an_error() {
    let tree = Tree::new("missing");
    std::fs::remove_dir_all(tree.0.join("specs")).unwrap();
    assert_eq!(tree.run().status.code(), Some(2));
}
