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
/// ([ARCH-001]); an edge missing from it needs review ([ARCH-082]).
const ALLOWED_EDGES: &[(&str, &[&str])] = &[
    ("idle-content", &[]),
    ("idle-sim", &["idle-content"]),
    ("idle-render", &[]),
    ("idle-render-stub", &["idle-render"]),
    // The record example's arena check: path-author is a dev-dependency only (examples), so the
    // library gains no edge; the owner approved it in place of an ADR (65640f4).
    ("idle-render-wenilla", &["idle-render", "path-author"]),
    ("idle-headless", &["idle-content", "idle-sim"]),
    (
        "idle-app",
        &[
            "idle-content",
            "idle-sim",
            "idle-render",
            "idle-render-stub",
            "idle-render-wenilla",
        ],
    ),
    ("vmangos-export", &["idle-content"]),
    ("asset-manifest", &["idle-content"]),
    // ADR-0047 D4: content for the segments and bosses, `path.json`'s own reader for its output.
    ("path-author", &["idle-content", "idle-render"]),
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

/// Compilers that build scripts run and that nothing links, so the reach checks
/// do not walk through them. `blake3` builds with `cc`, and the Bevy crates turn
/// on the `cc` feature that brings `jobserver`, which reaches `getrandom`; the
/// lock holds that one list for every user of `cc`, though `cargo tree -p
/// idle-sim` shows the sim has no such path.
const BUILD_TOOLS: &[&str] = &["cc"];

struct Package {
    in_workspace: bool,
    deps: BTreeSet<String>,
}

/// Minimal `Cargo.lock` reader: `[[package]]` blocks with `name`, optional
/// `source`, and a `dependencies` list whose entries are `"name"` or
/// `"name version (source)"`. A block ends at the next table header, so
/// trailing tables such as `[[patch.unused]]` are skipped.
///
/// A crate with one version is the node `name`; one with several has a node
/// `name version` each, since the Bevy crates share this lock and an old
/// `rand_core` of theirs reaching `getrandom` says nothing about the sim's. That
/// is how cargo spells its dependency entries, so an entry names exactly one
/// node. Two sources of one version share a node (union of their dependencies),
/// which can only over-report a path, never hide one. So can a feature: the lock
/// holds one dependency list per version, whoever enabled it.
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

    struct Block {
        name: String,
        version: Option<String>,
        in_workspace: bool,
        deps: Vec<String>,
    }
    let blocks: Vec<Block> = blocks
        .into_iter()
        .map(|lines| {
            let mut name = None;
            let mut version = None;
            let mut in_workspace = true;
            let mut deps = Vec::new();
            let mut in_deps = false;
            for line in lines {
                if in_deps {
                    if line.starts_with(']') {
                        in_deps = false;
                    } else if line.starts_with('"') {
                        deps.push(line.trim_end_matches(',').trim_matches('"').to_owned());
                    }
                } else if let Some(v) = line.strip_prefix("name = ") {
                    name = Some(v.trim_matches('"').to_owned());
                } else if let Some(v) = line.strip_prefix("version = ") {
                    version = Some(v.trim_matches('"').to_owned());
                } else if line.starts_with("source = ") {
                    in_workspace = false;
                } else if let Some(rest) = line.strip_prefix("dependencies = [") {
                    // Single-line form: `dependencies = ["a", "b"]`.
                    if let Some(inner) = rest.strip_suffix(']') {
                        deps.extend(
                            inner
                                .split(',')
                                .map(str::trim)
                                .filter(|e| !e.is_empty())
                                .map(|e| e.trim_matches('"').to_owned()),
                        );
                    } else {
                        in_deps = true;
                    }
                }
            }
            Block {
                name: name.expect("Cargo.lock package block without a name"),
                version,
                in_workspace,
                deps,
            }
        })
        .collect();

    let mut versions: BTreeMap<&str, BTreeSet<Option<&str>>> = BTreeMap::new();
    for block in &blocks {
        versions
            .entry(&block.name)
            .or_default()
            .insert(block.version.as_deref());
    }
    let node = |name: &str, version: Option<&str>| match version {
        Some(version) if versions.get(name).is_some_and(|v| v.len() > 1) => {
            format!("{name} {version}")
        }
        _ => name.to_owned(),
    };
    for block in &blocks {
        let deps = block.deps.iter().map(|entry| {
            let mut parts = entry.split(' ');
            let name = parts.next().unwrap_or_default();
            node(name, parts.next())
        });
        let pkg = packages
            .entry(node(&block.name, block.version.as_deref()))
            .or_insert(Package {
                in_workspace: block.in_workspace,
                deps: BTreeSet::new(),
            });
        pkg.in_workspace |= block.in_workspace;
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
            let crate_name = name.split(' ').next().unwrap_or_default();
            if BUILD_TOOLS.contains(&crate_name) {
                continue;
            }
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
        purity.contains(&"idle-sim -> helper 0.1.0 -> bevy_ecs".to_owned()),
        "{purity:?}"
    );
}

// [ARCH-022] [ARCH-062] The Bevy crates share the lock. A version only they use
// reaching getrandom is not a path from the sim, and the same version becomes
// one the moment the sim depends on it.
#[test]
fn another_crates_version_is_not_a_path_from_the_sim() {
    let lock_with = |sim_dep: &str| {
        format!(
            r#"
[[package]]
name = "idle-sim"
dependencies = ["rand_core {sim_dep}"]

[[package]]
name = "bevy_math"
source = "registry+x"
dependencies = ["rand_core 0.9.5"]

[[package]]
name = "rand_core"
version = "0.9.5"
source = "registry+x"
dependencies = ["getrandom"]

[[package]]
name = "rand_core"
version = "0.10.1"
source = "registry+x"

[[package]]
name = "getrandom"
version = "0.3.4"
source = "registry+x"
"#
        )
    };
    assert_eq!(
        entropy_violations(&parse_lock(&lock_with("0.10.1"))),
        Vec::<String>::new()
    );
    assert_eq!(
        entropy_violations(&parse_lock(&lock_with("0.9.5"))),
        vec!["idle-sim -> rand_core 0.9.5 -> getrandom".to_owned()]
    );
}

// [ARCH-022] A build tool's own dependencies are not linked into the sim, and
// the same crate reached any other way still is reported.
#[test]
fn the_walk_stops_at_a_build_tool() {
    let lock_with = |sim_deps: &str| {
        format!(
            r#"
[[package]]
name = "idle-sim"
dependencies = [{sim_deps}]

[[package]]
name = "cc"
source = "registry+x"
dependencies = ["jobserver"]

[[package]]
name = "jobserver"
source = "registry+x"
dependencies = ["getrandom"]

[[package]]
name = "getrandom"
source = "registry+x"
"#
        )
    };
    assert_eq!(
        entropy_violations(&parse_lock(&lock_with(r#""cc""#))),
        Vec::<String>::new()
    );
    assert_eq!(
        entropy_violations(&parse_lock(&lock_with(r#""cc", "jobserver""#))),
        vec!["idle-sim -> jobserver -> getrandom".to_owned()]
    );
}

// [ARCH-082] The source suffix cargo adds when one version has two sources still
// names the node, and a block's multi-line list is read the same way.
#[test]
fn a_dependency_entry_with_a_source_finds_its_node() {
    let text = r#"
[[package]]
name = "idle-sim"
dependencies = [
 "helper 0.2.0 (git+https://example.invalid/helper)",
]

[[package]]
name = "helper"
version = "0.1.0"
source = "registry+x"

[[package]]
name = "helper"
version = "0.2.0"
source = "git+https://example.invalid/helper"
dependencies = ["bevy_ecs"]

[[package]]
name = "bevy_ecs"
source = "registry+x"
"#;
    assert_eq!(
        purity_violations(&parse_lock(text)),
        vec!["idle-sim -> helper 0.2.0 -> bevy_ecs".to_owned()]
    );
}

// [ARCH-030] The adapter's real edges: the engine comes in, and only through it.
#[test]
fn the_real_lock_has_the_adapter_and_keeps_the_engine_out_of_pure_crates() {
    let packages = lock();
    let adapter = &packages["idle-render-wenilla"];
    assert!(adapter.in_workspace);
    assert!(adapter.deps.contains("idle-render"));
    assert!(adapter.deps.contains("benilla-world"));
    assert!(!packages["benilla-world"].in_workspace);
    assert_eq!(purity_violations(&packages), Vec::<String>::new());
}

// [ARCH-031] [ARCH-082] The stub is plain Bevy: no engine, and at wenilla's Bevy, because a second
// version would be a second node here (`parse_lock`), and the adapter and stub would not share one.
#[test]
fn the_stub_has_no_engine_and_the_lock_has_one_bevy() {
    let packages = lock();
    let stub = &packages["idle-render-stub"];
    assert!(stub.deps.contains("idle-render"));
    assert!(stub.deps.contains("bevy"), "{:?}", stub.deps);
    assert_eq!(
        reach_violations(&packages, &["idle-render-stub"], &["benilla", "wenilla"]),
        Vec::<String>::new()
    );
    assert_eq!(
        packages
            .keys()
            .filter(|name| name.split(' ').next() == Some("bevy"))
            .collect::<Vec<_>>(),
        ["bevy"]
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
