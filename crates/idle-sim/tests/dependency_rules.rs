//! Dependency-graph fence: the workspace crate graph must match spec 01 §4,
//! and the pure crates must not reach Bevy or wenilla even transitively.
//! Spec 01 §12 asks for this test so a stray dependency fails CI, not just
//! review. Reads `Cargo.lock`, which lists every package with its normal,
//! build, and dev dependencies; workspace crates are the ones with no
//! `source`. The sim crates must not reach an OS entropy source either.
//! Tags: ARCH-001, ARCH-010, ARCH-020, ARCH-022, ARCH-062, ARCH-082.

// Test-only file I/O: this reads the lock file, it is not sim code.
#![allow(clippy::disallowed_methods)]

use std::collections::{BTreeMap, BTreeSet};

/// Allowed workspace edges from spec 01 §4 (crate -> crates it may depend
/// on). A crate missing from this table is a new crate, which needs an ADR
/// ([ARCH-001]); an edge missing from it needs review ([ARCH-082]). The
/// Bevy crates and tools/ are listed when their phase adds them.
const ALLOWED_EDGES: &[(&str, &[&str])] = &[
    ("idle-content", &[]),
    ("idle-sim", &["idle-content"]),
    ("idle-render", &[]),
    ("idle-headless", &["idle-content", "idle-sim"]),
    ("vmangos-export", &["idle-content"]),
];

/// Crates that must stay pure Rust, and package-name prefixes they must not
/// reach through any path ([ARCH-010], [ARCH-020], spec 01 §3 and §4.3;
/// idle-headless is "pure Rust, bin").
const PURE_CRATES: &[&str] = &["idle-content", "idle-sim", "idle-render", "idle-headless"];
const BANNED_PREFIXES: &[&str] = &["bevy", "wenilla", "benilla"];

/// Entropy sources the sim crates must not reach through any path. The only
/// nondeterminism allowed into `idle-sim` is the seed, commands, and the
/// wall-clock argument to offline simulation ([ARCH-022]); RNG is
/// `rand_pcg` seeded from the save ([ARCH-062]). rand_core 0.10 moved OS
/// entropy (`SysRng`, the old `OsRng`/`from_os_rng`) into `getrandom`, so
/// keeping that crate out of the graph keeps OS entropy out of the sim.
/// `fastrand` is banned too: off wasm its global RNG seeds itself from
/// `Instant::now()`, the thread id and `DefaultHasher` without `getrandom`,
/// and those calls sit inside the dependency where clippy.toml cannot see
/// them. Scoped to the sim crates (CLAUDE.md "Sim purity"): the front ends
/// may need entropy to pick a seed for a new save.
const ENTROPY_FREE_CRATES: &[&str] = &["idle-content", "idle-sim"];
const ENTROPY_PREFIXES: &[&str] = &["getrandom", "fastrand"];

struct Package {
    in_workspace: bool,
    deps: BTreeSet<String>,
}

/// Minimal `Cargo.lock` reader: `[[package]]` blocks with `name`, optional
/// `source`, and a `dependencies` list whose entries are `"name"` or
/// `"name version (source)"`. A block ends at the next table header, so
/// trailing tables such as `[[patch.unused]]` are skipped. Versions of one
/// crate are merged by name (union of their dependencies), which can only
/// over-report a path, never hide one.
fn parse_lock(text: &str) -> BTreeMap<String, Package> {
    let mut packages: BTreeMap<String, Package> = BTreeMap::new();
    let mut blocks = Vec::new();
    let mut current: Option<Vec<&str>> = None;
    for line in text.lines() {
        // Table headers start in column 0; a dependency list's closing `]`
        // does not start with `[`.
        if line.starts_with('[') {
            blocks.extend(current.take());
            if line.trim() == "[[package]]" {
                current = Some(Vec::new());
            }
        } else if let Some(block) = current.as_mut() {
            block.push(line.trim());
        }
    }
    blocks.extend(current);
    for block in blocks {
        let mut name = None;
        let mut in_workspace = true;
        let mut deps = BTreeSet::new();
        let mut in_deps = false;
        for line in block {
            if in_deps {
                if line.starts_with(']') {
                    in_deps = false;
                } else if let Some(entry) = line.strip_prefix('"') {
                    let dep = entry.split([' ', '"']).next().unwrap_or_default();
                    deps.insert(dep.to_owned());
                }
            } else if let Some(v) = line.strip_prefix("name = ") {
                name = Some(v.trim_matches('"').to_owned());
            } else if line.starts_with("source = ") {
                in_workspace = false;
            } else if let Some(rest) = line.strip_prefix("dependencies = [") {
                // Single-line form: `dependencies = ["a", "b"]`.
                if let Some(inner) = rest.strip_suffix(']') {
                    for entry in inner.split(',').map(str::trim).filter(|e| !e.is_empty()) {
                        let dep = entry
                            .trim_matches('"')
                            .split(' ')
                            .next()
                            .unwrap_or_default();
                        deps.insert(dep.to_owned());
                    }
                } else {
                    in_deps = true;
                }
            }
        }
        let name = name.expect("Cargo.lock package block without a name");
        let pkg = packages.entry(name).or_insert(Package {
            in_workspace,
            deps: BTreeSet::new(),
        });
        pkg.in_workspace |= in_workspace;
        pkg.deps.extend(deps);
    }
    packages
}

fn lock() -> BTreeMap<String, Package> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock");
    let text = std::fs::read_to_string(path).expect("read workspace Cargo.lock");
    parse_lock(&text)
}

fn allowed() -> BTreeMap<&'static str, BTreeSet<&'static str>> {
    ALLOWED_EDGES
        .iter()
        .map(|(krate, deps)| (*krate, deps.iter().copied().collect()))
        .collect()
}

/// Workspace crates or edges not in [`ALLOWED_EDGES`].
fn edge_violations(packages: &BTreeMap<String, Package>) -> Vec<String> {
    let allowed = allowed();
    let mut violations = Vec::new();
    for (name, pkg) in packages.iter().filter(|(_, p)| p.in_workspace) {
        let Some(ok) = allowed.get(name.as_str()) else {
            violations.push(format!(
                "{name}: not in spec 01 §4 (new crates need an ADR, [ARCH-001])"
            ));
            continue;
        };
        for dep in &pkg.deps {
            let dep_in_workspace = packages.get(dep).is_some_and(|p| p.in_workspace);
            if dep_in_workspace && !ok.contains(dep.as_str()) {
                violations.push(format!(
                    "{name} -> {dep}: edge not in spec 01 §4 [ARCH-082]"
                ));
            }
        }
    }
    violations
}

/// Paths from a pure crate to a banned package, one per banned package.
fn purity_violations(packages: &BTreeMap<String, Package>) -> Vec<String> {
    reach_violations(packages, PURE_CRATES, BANNED_PREFIXES)
}

/// Paths from a sim crate to an OS entropy source, one per package.
fn entropy_violations(packages: &BTreeMap<String, Package>) -> Vec<String> {
    reach_violations(packages, ENTROPY_FREE_CRATES, ENTROPY_PREFIXES)
}

/// Fence roots that are not workspace packages in the lock. The walks skip
/// a root they cannot find, so a renamed or mistyped root would make its
/// check pass vacuously; this names it instead.
fn missing_roots(packages: &BTreeMap<String, Package>) -> Vec<&'static str> {
    PURE_CRATES
        .iter()
        .chain(ENTROPY_FREE_CRATES)
        .copied()
        .filter(|root| !packages.get(*root).is_some_and(|p| p.in_workspace))
        .collect()
}

/// Paths from each of `roots` to every package whose name starts with one
/// of `banned`, one path per (root, package).
fn reach_violations(
    packages: &BTreeMap<String, Package>,
    roots: &[&str],
    banned: &[&str],
) -> Vec<String> {
    let mut violations = Vec::new();
    for root in roots {
        // Transitive closure from `root`, remembering one parent per node so
        // a violation names the path that pulled the banned crate in.
        let mut parent: BTreeMap<&str, &str> = BTreeMap::new();
        let mut stack = vec![*root];
        let mut seen = BTreeSet::from([*root]);
        while let Some(name) = stack.pop() {
            let Some(pkg) = packages.get(name) else {
                continue;
            };
            for dep in &pkg.deps {
                if seen.insert(dep.as_str()) {
                    parent.insert(dep.as_str(), name);
                    stack.push(dep.as_str());
                }
            }
        }
        for name in &seen {
            if banned.iter().any(|p| name.starts_with(p)) {
                let mut path = vec![*name];
                while let Some(up) = parent.get(path[path.len() - 1]) {
                    path.push(up);
                }
                path.reverse();
                violations.push(path.join(" -> "));
            }
        }
    }
    violations
}

// [ARCH-001] [ARCH-082]
#[test]
fn workspace_edges_match_spec_01_section_4() {
    let violations = edge_violations(&lock());
    assert!(
        violations.is_empty(),
        "dependency rules broken:\n{}",
        violations.join("\n")
    );
}

// [ARCH-010] [ARCH-020]
#[test]
fn pure_crates_never_reach_bevy_or_wenilla() {
    let violations = purity_violations(&lock());
    assert!(
        violations.is_empty(),
        "pure crate reaches a banned crate:\n{}",
        violations.join("\n")
    );
}

// [ARCH-010] [ARCH-022] Every fence root is in the real lock, so neither
// reach check passes by finding nothing to walk.
#[test]
fn fence_roots_are_workspace_packages() {
    let missing = missing_roots(&lock());
    assert!(
        missing.is_empty(),
        "fence roots not in Cargo.lock: {missing:?}"
    );
}

// [ARCH-022] [ARCH-062]
#[test]
fn sim_crates_never_reach_os_entropy() {
    let violations = entropy_violations(&lock());
    assert!(
        violations.is_empty(),
        "sim crate reaches an OS entropy source:\n{}",
        violations.join("\n")
    );
}

// The reader itself, on the lock-file shapes cargo writes.
#[test]
fn lock_parser_reads_workspace_and_registry_packages() {
    let text = r#"
version = 4

[[package]]
name = "idle-sim"
version = "0.1.0"
dependencies = [
 "idle-content",
 "rand_pcg 0.3.1",
 "serde 1.0.0 (registry+https://github.com/rust-lang/crates.io-index)",
]

[[package]]
name = "rand_pcg"
version = "0.3.1"
source = "registry+https://github.com/rust-lang/crates.io-index"
dependencies = ["rand_core"]
"#;
    let p = parse_lock(text);
    let sim = &p["idle-sim"];
    assert!(sim.in_workspace);
    assert_eq!(
        sim.deps.iter().map(String::as_str).collect::<Vec<_>>(),
        ["idle-content", "rand_pcg", "serde"]
    );
    assert!(!p["rand_pcg"].in_workspace);
    assert!(p["rand_pcg"].deps.contains("rand_core"));
}

// [ARCH-001] [ARCH-010] [ARCH-082] A planted back edge, a planted new
// crate, and a planted transitive Bevy path are all reported.
#[test]
fn violations_are_detected() {
    let text = r#"
[[package]]
name = "idle-content"
dependencies = ["idle-sim"]

[[package]]
name = "idle-sim"
dependencies = ["helper"]

[[package]]
name = "idle-extra"

[[package]]
name = "helper"
source = "registry+x"
dependencies = ["bevy_ecs"]

[[package]]
name = "bevy_ecs"
source = "registry+x"
"#;
    let p = parse_lock(text);
    let edges = edge_violations(&p);
    assert!(
        edges
            .iter()
            .any(|v| v.starts_with("idle-content -> idle-sim")),
        "{edges:?}"
    );
    assert!(
        edges
            .iter()
            .any(|v| v.starts_with("idle-extra: not in spec")),
        "{edges:?}"
    );
    assert_eq!(edges.len(), 2, "{edges:?}");
    let purity = purity_violations(&p);
    assert!(
        purity.contains(&"idle-sim -> helper -> bevy_ecs".to_owned()),
        "{purity:?}"
    );
    assert!(
        purity.contains(&"idle-content -> idle-sim -> helper -> bevy_ecs".to_owned()),
        "{purity:?}"
    );
}

// [ARCH-010] [ARCH-020] Two versions of one crate: the second block must not
// hide the first one's path to Bevy.
#[test]
fn duplicate_versions_keep_every_dependency() {
    let text = r#"
[[package]]
name = "idle-sim"
dependencies = ["helper 0.1.0"]

[[package]]
name = "helper"
version = "0.1.0"
source = "registry+x"
dependencies = ["bevy_ecs"]

[[package]]
name = "helper"
version = "0.2.0"
source = "registry+x"

[[package]]
name = "bevy_ecs"
source = "registry+x"
"#;
    let purity = purity_violations(&parse_lock(text));
    assert!(
        purity.contains(&"idle-sim -> helper -> bevy_ecs".to_owned()),
        "{purity:?}"
    );
}

// [ARCH-082] Tables after the packages (cargo writes `[[patch.unused]]` for an
// unused `[patch]`) must not leak into the last package.
#[test]
fn trailing_tables_do_not_leak_into_last_package() {
    let text = r#"
[[package]]
name = "idle-sim"

[[package]]
name = "idle-content"
dependencies = ["idle-sim"]

[[patch.unused]]
name = "foo"
version = "1.0.0"
source = "git+https://example.invalid/foo"
"#;
    let p = parse_lock(text);
    assert_eq!(
        p.keys().map(String::as_str).collect::<Vec<_>>(),
        ["idle-content", "idle-sim"]
    );
    let edges = edge_violations(&p);
    assert!(
        edges
            .iter()
            .any(|v| v.starts_with("idle-content -> idle-sim")),
        "{edges:?}"
    );
}

// [ARCH-020] idle-headless is "pure Rust, bin" (spec 01 §3): no Bevy either.
#[test]
fn headless_is_checked_for_purity() {
    let text = r#"
[[package]]
name = "idle-headless"
dependencies = ["bevy"]

[[package]]
name = "bevy"
source = "registry+x"
"#;
    let purity = purity_violations(&parse_lock(text));
    assert!(
        purity.contains(&"idle-headless -> bevy".to_owned()),
        "{purity:?}"
    );
}

// [ARCH-022] [ARCH-062] A planted getrandom path from the sim crates is
// reported, whether direct or only through registry crates (here the RNG
// crates, standing in for any crate that adds getrandom); the front ends may
// reach it.
#[test]
fn planted_getrandom_path_is_detected() {
    let text = r#"
[[package]]
name = "idle-content"
dependencies = ["getrandom 0.3.3"]

[[package]]
name = "idle-sim"
dependencies = ["rand_pcg 0.10.2"]

[[package]]
name = "idle-headless"
dependencies = ["idle-sim", "getrandom 0.3.3"]

[[package]]
name = "rand_pcg"
version = "0.10.2"
source = "registry+x"
dependencies = ["rand_core"]

[[package]]
name = "rand_core"
version = "0.10.1"
source = "registry+x"
dependencies = ["getrandom"]

[[package]]
name = "getrandom"
version = "0.3.3"
source = "registry+x"
"#;
    let entropy = entropy_violations(&parse_lock(text));
    assert_eq!(
        entropy,
        vec![
            "idle-content -> getrandom".to_owned(),
            "idle-sim -> rand_pcg -> rand_core -> getrandom".to_owned(),
        ],
    );
}

// [ARCH-022] fastrand seeds its global RNG from the clock and thread id
// without getrandom; a sim crate reaching it is reported.
#[test]
fn planted_fastrand_path_is_detected() {
    let text = r#"
[[package]]
name = "idle-sim"
dependencies = ["fastrand"]

[[package]]
name = "fastrand"
version = "2.5.0"
source = "registry+x"
"#;
    let entropy = entropy_violations(&parse_lock(text));
    assert_eq!(entropy, vec!["idle-sim -> fastrand".to_owned()]);
}

// [ARCH-010] A lock that lacks a fence root, or has it only as a registry
// package, is reported rather than walked as empty.
#[test]
fn missing_fence_root_is_detected() {
    let text = r#"
[[package]]
name = "idle-content"

[[package]]
name = "idle-render"

[[package]]
name = "idle-headless"

[[package]]
name = "idle-sim"
version = "0.1.0"
source = "registry+x"
"#;
    assert_eq!(
        missing_roots(&parse_lock(text)),
        vec!["idle-sim", "idle-sim"]
    );
}

// [SAVE-010] The sim's half: `idle-sim` reaches no storage backend through any
// dependency, and its source names none, so where a save lives stays up to the
// front end (spec 11 §3.2). The `SaveStore` half is Phase 4.
#[test]
fn sim_reaches_no_storage_backend() {
    const BACKENDS: &[&str] = &[
        "directories",
        "dirs",
        "gloo-storage",
        "indexed_db",
        "idb",
        "js-sys",
        "rexie",
        "web-sys",
    ];
    let violations = reach_violations(&lock(), &["idle-sim"], BACKENDS);
    assert_eq!(violations, Vec::<String>::new());

    fn scan(dir: &std::path::Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                scan(&path, found);
                continue;
            }
            // Test modules may read fixtures.
            let name = path.file_name().unwrap().to_string_lossy();
            if name == "tests.rs" || name.ends_with("_tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for word in [
                "std::fs",
                "localStorage",
                "indexedDB",
                "IndexedDB",
                "ProjectDirs",
            ] {
                if text.contains(word) {
                    found.push(format!("{}: {word}", path.display()));
                }
            }
        }
    }
    let mut found = Vec::new();
    scan(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    assert_eq!(found, Vec::<String>::new());
}
