//! `balance-check`, `balance-diff`, `balance-verify`: spec 12 §3.6. Tags:
//! TEST-051, TEST-052, TEST-053.
//!
//! Targets (`balance/targets.json`, `kind: balance_targets`) name a
//! report metric by JSON path. Two path endings are derived, not stored:
//! `<map>.max_share_bp` (the largest entry's share of the map's sum, e.g.
//! `wipe_by_node.max_share_bp`) and `<by_spec>.dps_spread_bp` (max − min
//! share among the damage-role specs, roles from content).
//!
//! A target with a `baseline` preset compares two reports of one dungeon
//! (composition targets, e.g. `target:healer_matters`): its metric is
//! `<stem>_delta_bp`, read as `<stem>_bp` of the baseline's report minus
//! `<stem>_bp` of the `preset`'s, e.g. `clear_rate_delta_bp` =
//! `clear(standard_comp) - clear(no_healer)`. The pair must share the
//! content hash (else the line is `missing`, "content differs", and names
//! the report(s) not made with the current pack; a report with no hash
//! never matches); a pair
//! with different `runs` or `seed_base` is compared and the line says so.
//! Each of the two reports must also have been made with its preset as it
//! is now (`party_spec_hash` equal to the preset's hash in `--presets`),
//! else the line is `missing`, "preset differs", and names the preset(s) to
//! re-simulate; a report with no `party_spec_hash` never matches.
//!
//! A `career_*` metric (ADR-0048 D6, task 5.3.1) is read from the latest
//! career report (`kind: career_report`, by `generated` then file name) in
//! `--career` (default `balance/career`), not from a dungeon report: the
//! path after `career_` is resolved in that report, under
//! `dungeons.<dungeon>` when the target names a dungeon (`*`: each dungeon
//! in the report), else from its top. Such a target names no `preset` or
//! `baseline`. A report made with other content is still read, and the line
//! says so. E.g. `career_first_clear_runs.p50` with `dungeon:ragefire_chasm`,
//! `career_at_hours.8.hero_level.p50`, `career_level_cap.hours.p50`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use idle_content::ContentDb;
use idle_content::common::Role;
use idle_content::id::SpecId;
use serde::Deserialize;
use serde_json::Value;

use crate::run::load_content;
use crate::simulate::{Report, Setup, find_preset, lookup_preset, preset_hash, simulate_report};
use crate::{EXIT_USAGE, USAGE};

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    pub id: String,
    #[serde(default)]
    pub dungeon: Option<String>,
    #[serde(default)]
    pub preset: Option<String>,
    /// The preset `preset` is compared against (a `*_delta_bp` metric).
    #[serde(default)]
    pub baseline: Option<String>,
    pub metric: String,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    /// Checked by the determinism tests, not by a report (spec 12 §3.3).
    #[serde(default)]
    pub exact: Option<bool>,
}

#[derive(Deserialize)]
struct TargetsFile {
    kind: String,
    items: Vec<Target>,
}

fn read_targets(file: &Path) -> Result<Vec<Target>> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let parsed: TargetsFile =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", file.display()))?;
    if parsed.kind != "balance_targets" {
        bail!(
            "{}: kind is `{}`, not `balance_targets`",
            file.display(),
            parsed.kind
        );
    }
    for t in &parsed.items {
        if t.metric.starts_with(CAREER) && (t.preset.is_some() || t.baseline.is_some()) {
            bail!(
                "{}: {}: a `{CAREER}*` metric reads the career report and names no `preset` or `baseline`",
                file.display(),
                t.id
            );
        }
        let delta = t.metric.ends_with(DELTA);
        if delta != t.baseline.is_some() {
            bail!(
                "{}: {}: a `baseline` goes with a `*{DELTA}` metric and only with one",
                file.display(),
                t.id
            );
        }
        if let Some(b) = t.baseline.as_deref() {
            if b == "*" {
                bail!(
                    "{}: {}: `baseline` names one preset, not `*`",
                    file.display(),
                    t.id
                );
            }
            // A missing or `*` preset would also match the baseline's own
            // reports and compare it with itself (a delta of 0).
            match t.preset.as_deref() {
                None | Some("*") => bail!(
                    "{}: {}: a `baseline` target names one `preset`, not `*`",
                    file.display(),
                    t.id
                ),
                Some(p) if p == b => bail!(
                    "{}: {}: `preset` and `baseline` are the same preset",
                    file.display(),
                    t.id
                ),
                Some(_) => {}
            }
        }
    }
    Ok(parsed.items)
}

/// The ending of a metric that compares a preset with its `baseline`.
const DELTA: &str = "_delta_bp";

/// The start of a metric read from the career report.
const CAREER: &str = "career_";

/// The latest career report in `dir` (by `generated`, then file name), if
/// `dir` exists and has one.
fn latest_career(dir: &Path) -> Result<Option<(PathBuf, Value)>> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let mut latest: Option<(PathBuf, Value)> = None;
    for file in files {
        let report = read_report(&file)?;
        if report["kind"].as_str() != Some("career_report") {
            continue;
        }
        let g = report["generated"].as_str().unwrap_or("");
        if latest
            .as_ref()
            .is_none_or(|(_, old)| old["generated"].as_str().unwrap_or("") <= g)
        {
            latest = Some((file, report));
        }
    }
    Ok(latest)
}

/// One `career_*` target's lines against the latest career report.
/// Returns (pass, warn, missing).
fn check_career(
    t: &Target,
    career: Option<&(PathBuf, Value)>,
    current: &str,
    db: &ContentDb,
) -> (u32, u32, u32) {
    let path = t.metric.strip_prefix(CAREER).unwrap_or(&t.metric);
    let Some((file, report)) = career else {
        println!("missing {:<28} {}: no career report", t.id, t.metric);
        return (0, 0, 1);
    };
    let note = if report["content"]["hash"].as_str() == Some(current) {
        String::new()
    } else {
        format!(
            " (content differs: {} vs {}; re-run `career`)",
            short_hash(report),
            short(Some(current))
        )
    };
    let scopes: Vec<(String, &Value)> = match t.dungeon.as_deref() {
        None => vec![("career".to_owned(), report)],
        Some("*") => report["dungeons"]
            .as_object()
            .map(|m| m.iter().map(|(d, v)| (d.clone(), v)).collect())
            .unwrap_or_default(),
        Some(d) => vec![(d.to_owned(), &report["dungeons"][d])],
    };
    if scopes.is_empty() {
        println!(
            "missing {:<28} {}: {} has no dungeons",
            t.id,
            t.metric,
            file.display()
        );
        return (0, 0, 1);
    }
    let (mut pass, mut warn, mut missing) = (0, 0, 0);
    for (scope, node) in scopes {
        match metric(node, path, db) {
            Some(v) if in_band(t, v) => {
                println!(
                    "pass    {:<28} {scope} {} = {v} {}{note}",
                    t.id,
                    t.metric,
                    band(t)
                );
                pass += 1;
            }
            Some(v) => {
                println!(
                    "warn    {:<28} {scope} {} = {v} {}{note}",
                    t.id,
                    t.metric,
                    band(t)
                );
                warn += 1;
            }
            None => {
                // A percentile of a goal too few seeds reached is left out
                // of the report: say how many did.
                let reached = node["reached_bp"]
                    .as_u64()
                    .or_else(|| {
                        path.split('.')
                            .next()
                            .and_then(|head| node[head]["reached_bp"].as_u64())
                    })
                    .map(|bp| format!(" (reached by {bp} bp of seeds)"))
                    .unwrap_or_default();
                println!(
                    "missing {:<28} {scope} {}: not in the career report{reached}{note}",
                    t.id, t.metric
                );
                missing += 1;
            }
        }
    }
    (pass, warn, missing)
}

/// A `baseline` target's value for one dungeon: the baseline report's
/// `<stem>_bp` minus the compared preset's.
fn delta_metric(baseline: &Value, report: &Value, path: &str, db: &ContentDb) -> Option<f64> {
    let stem = path.strip_suffix(DELTA)?;
    let single = format!("{stem}_bp");
    Some(metric(baseline, &single, db)? - metric(report, &single, db)?)
}

/// The first 12 hex digits of a report's content hash, for a line.
fn short_hash(report: &Value) -> String {
    short(report["content"]["hash"].as_str())
}

/// The first 12 hex digits of a `blake3:` hash, or `none`.
fn short(hash: Option<&str>) -> String {
    let hash = hash.unwrap_or("none");
    let hex = hash.strip_prefix("blake3:").unwrap_or(hash);
    hex.chars().take(12).collect()
}

/// The current [`preset_hash`] of each preset id asked for, looked up in
/// `dir` once; `None` when `dir` has no such preset. A `dir` or preset file
/// that cannot be read or parsed is an error, not a preset edited since.
struct PresetHashes<'a> {
    dir: &'a Path,
    known: BTreeMap<String, Option<String>>,
}

impl PresetHashes<'_> {
    fn get(&mut self, id: &str) -> Result<Option<String>> {
        if let Some(known) = self.known.get(id) {
            return Ok(known.clone());
        }
        let now = lookup_preset(id, self.dir)?.map(|p| preset_hash(&p));
        self.known.insert(id.to_owned(), now.clone());
        Ok(now)
    }
}

/// A note for a delta line whose two reports (same content) were run with
/// different `runs` or `seed_base`: the delta still compares the same
/// game, but over different samples, so the line says so.
fn sample_note(baseline: &Value, report: &Value) -> String {
    let differs: Vec<String> = ["runs", "seed_base"]
        .into_iter()
        .filter(|k| baseline[*k] != report[*k])
        .map(|k| format!("{k} {} vs {}", baseline[k], report[k]))
        .collect();
    if differs.is_empty() {
        String::new()
    } else {
        format!(" (samples differ: {})", differs.join(", "))
    }
}

fn read_report(file: &Path) -> Result<Value> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", file.display()))
}

/// The latest report (by `generated`, then file name) per (dungeon,
/// party spec) in `dir`; files that are not reports are skipped, and so
/// are reports with run modifiers: targets describe unmodified runs, so a
/// modified report never stands in for the preset's baseline.
fn latest_reports(dir: &Path) -> Result<BTreeMap<(String, String), (PathBuf, Value)>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let mut latest: BTreeMap<(String, String), (PathBuf, Value)> = BTreeMap::new();
    for file in files {
        let report = read_report(&file)?;
        let (Some(d), Some(p), Some(g)) = (
            report["dungeon"].as_str(),
            report["party_spec"].as_str(),
            report["generated"].as_str(),
        ) else {
            continue;
        };
        if report["modifiers"]
            .as_array()
            .is_some_and(|m| !m.is_empty())
        {
            continue;
        }
        let key = (d.to_owned(), p.to_owned());
        let newer = latest
            .get(&key)
            .is_none_or(|(_, old)| old["generated"].as_str().unwrap_or("") <= g);
        if newer {
            latest.insert(key, (file, report));
        }
    }
    Ok(latest)
}

fn matches(pattern: Option<&str>, value: &str) -> bool {
    pattern.is_none_or(|p| p == "*" || p == value)
}

/// Resolves `metric` in `report`, including the derived endings.
pub(crate) fn metric(report: &Value, path: &str, db: &ContentDb) -> Option<f64> {
    let parts: Vec<&str> = path.split('.').collect();
    let mut node = report;
    for (i, part) in parts.iter().enumerate() {
        match node.get(part) {
            Some(next) => node = next,
            None if i + 1 == parts.len() => {
                let map = node.as_object()?;
                let values = |only_dps: bool| -> Vec<f64> {
                    map.iter()
                        .filter(|(k, _)| {
                            !only_dps
                                || SpecId::new(k)
                                    .ok()
                                    .and_then(|s| db.by_id(&s))
                                    .is_some_and(|s| s.role == Role::Dps)
                        })
                        .filter_map(|(_, v)| v.as_f64())
                        .collect()
                };
                return match *part {
                    "max_share_bp" => {
                        let v = values(false);
                        let sum: f64 = v.iter().sum();
                        let max = v.iter().copied().fold(0.0, f64::max);
                        Some(if sum > 0.0 {
                            (max * 10_000.0 / sum).floor()
                        } else {
                            0.0
                        })
                    }
                    "dps_spread_bp" => {
                        let v = values(true);
                        if v.is_empty() {
                            return None;
                        }
                        let max = v.iter().copied().fold(f64::MIN, f64::max);
                        let min = v.iter().copied().fold(f64::MAX, f64::min);
                        Some(max - min)
                    }
                    _ => None,
                };
            }
            None => return None,
        }
    }
    node.as_f64()
}

/// `(wipes, runs)` when the report's `wipe_by_node` sums to under 1 % of
/// its `runs` (issue #42: too few wipes for `wipe_spread` to mean anything).
fn few_wipes(report: &Value) -> Option<(u64, u64)> {
    let runs = report["runs"].as_u64()?;
    let wipes: u64 = report["wipe_by_node"]
        .as_object()?
        .values()
        .filter_map(Value::as_u64)
        .sum();
    (wipes * 100 < runs).then_some((wipes, runs))
}

fn band(t: &Target) -> String {
    let n = |v: Option<f64>| v.map_or("-".to_owned(), |v| format!("{v}"));
    format!("[{}, {}]", n(t.min), n(t.max))
}

fn in_band(t: &Target, v: f64) -> bool {
    t.min.is_none_or(|m| v >= m) && t.max.is_none_or(|m| v <= m)
}

/// `balance-check [--reports DIR] [--targets FILE] [--content DIR]
/// [--presets DIR] [--strict]`: one line per (target, matching report):
/// `pass`, `warn` (outside the band), `missing` (no report, or the report
/// lacks the metric, or a `baseline` target has no baseline report for the
/// dungeon, one of different content, or one of the pair was made with a
/// preset edited since), `skip` (`exact` targets, proven by tests, and
/// `wipe_by_node.max_share_bp` where wipes are under 1 % of the runs). Exit 0 unless
/// `--strict` and anything warned or was missing (`[TEST-051]`).
pub(crate) fn check(args: &[String]) -> ExitCode {
    match check_inner(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(err) => {
            eprintln!("idle-headless: {err:#}");
            ExitCode::from(EXIT_USAGE)
        }
    }
}

fn check_inner(args: &[String]) -> Result<bool> {
    let mut reports = PathBuf::from("balance/reports");
    let mut targets = PathBuf::from("balance/targets.json");
    let mut content = PathBuf::from("content/base");
    let mut presets = PathBuf::from("balance/presets");
    let mut career = PathBuf::from("balance/career");
    let mut strict = false;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if flag == "--strict" {
            strict = true;
            continue;
        }
        let value = it
            .next()
            .with_context(|| format!("balance-check: `{flag}` needs a value\n{USAGE}"))?;
        match flag.as_str() {
            "--reports" => reports = PathBuf::from(value),
            "--targets" => targets = PathBuf::from(value),
            "--content" => content = PathBuf::from(value),
            "--presets" => presets = PathBuf::from(value),
            "--career" => career = PathBuf::from(value),
            _ => bail!("balance-check: unknown flag `{flag}`\n{USAGE}"),
        }
    }
    let db = load_content(&content)?;
    let targets = read_targets(&targets)?;
    let latest = latest_reports(&reports)?;
    let latest_career = latest_career(&career)?;
    let current = idle_sim::replay::content_hash(&db);
    let mut preset_hashes = PresetHashes {
        dir: &presets,
        known: BTreeMap::new(),
    };
    let (mut pass, mut warn, mut missing, mut skip) = (0, 0, 0, 0);
    for t in &targets {
        if t.exact.is_some() {
            println!(
                "skip    {:<28} {} (exact: checked by the determinism tests)",
                t.id, t.metric
            );
            skip += 1;
            continue;
        }
        if t.metric.starts_with(CAREER) {
            let (p, w, m) = check_career(t, latest_career.as_ref(), &current, &db);
            pass += p;
            warn += w;
            missing += m;
            continue;
        }
        let hits: Vec<_> = latest
            .iter()
            .filter(|((d, p), _)| {
                matches(t.dungeon.as_deref(), d) && matches(t.preset.as_deref(), p)
            })
            .collect();
        if hits.is_empty() {
            println!(
                "missing {:<28} {} {} {}: no report",
                t.id,
                t.dungeon.as_deref().unwrap_or("*"),
                t.preset.as_deref().unwrap_or("*"),
                t.metric
            );
            missing += 1;
            continue;
        }
        for ((d, p), (_, report)) in hits {
            let (value, note) = match t.baseline.as_deref() {
                None => (metric(report, &t.metric, &db), String::new()),
                Some(b) => {
                    let Some((_, base)) = latest.get(&(d.clone(), b.to_owned())) else {
                        println!(
                            "missing {:<28} {d} {p} {}: no {b} report to compare with",
                            t.id, t.metric
                        );
                        missing += 1;
                        continue;
                    };
                    // Two reports of different content measure different
                    // games: their delta is no reading of either. A report
                    // with no hash matches nothing, not even another one.
                    let hash = |r: &Value| r["content"]["hash"].as_str().map(str::to_owned);
                    let (base_hash, hash_of) = (hash(base), hash(report));
                    if base_hash.is_none() || base_hash != hash_of {
                        let stale: Vec<&str> = [(b, &base_hash), (p.as_str(), &hash_of)]
                            .into_iter()
                            .filter(|(_, h)| h.as_deref() != Some(current.as_str()))
                            .map(|(name, _)| name)
                            .collect();
                        let redo = if stale.len() == 1 { stale[0] } else { "both" };
                        println!(
                            "missing {:<28} {d} {b} - {p} {}: content differs ({} vs {}); re-simulate {redo}",
                            t.id,
                            t.metric,
                            short_hash(base),
                            short_hash(report)
                        );
                        missing += 1;
                        continue;
                    }
                    // The same content but a preset edited since its report
                    // (task 1.9.8): that report measures another party.
                    let mut edited: Vec<(&str, String)> = Vec::new();
                    for (name, r) in [(b, base), (p.as_str(), report)] {
                        let now = preset_hashes.get(name)?;
                        let then = r["party_spec_hash"].as_str();
                        if then.is_none() || then != now.as_deref() {
                            edited.push((
                                name,
                                format!("{name} {} vs now {}", short(then), short(now.as_deref())),
                            ));
                        }
                    }
                    if !edited.is_empty() {
                        let redo = if edited.len() == 1 {
                            edited[0].0
                        } else {
                            "both"
                        };
                        let what: Vec<&str> = edited.iter().map(|(_, w)| w.as_str()).collect();
                        println!(
                            "missing {:<28} {d} {b} - {p} {}: preset differs ({}); re-simulate {redo}",
                            t.id,
                            t.metric,
                            what.join(", ")
                        );
                        missing += 1;
                        continue;
                    }
                    (
                        delta_metric(base, report, &t.metric, &db),
                        sample_note(base, report),
                    )
                }
            };
            // Issue #42: where wipes from the map are under 1 % of the
            // runs, how they spread says nothing (one wipe in 10 000 is
            // 100 % of the wipes), so the line is a `skip`.
            if t.baseline.is_none()
                && t.metric == "wipe_by_node.max_share_bp"
                && let Some((wipes, runs)) = few_wipes(report)
            {
                println!(
                    "skip    {:<28} {d} {p} {}: {wipes} wipes in {runs} runs, under 1 %",
                    t.id, t.metric
                );
                skip += 1;
                continue;
            }
            let p = match t.baseline.as_deref() {
                Some(b) => format!("{b} - {p}"),
                None => p.clone(),
            };
            match value {
                Some(v) if in_band(t, v) => {
                    println!(
                        "pass    {:<28} {d} {p} {} = {v} {}{note}",
                        t.id,
                        t.metric,
                        band(t)
                    );
                    pass += 1;
                }
                Some(v) => {
                    println!(
                        "warn    {:<28} {d} {p} {} = {v} {}{note}",
                        t.id,
                        t.metric,
                        band(t)
                    );
                    warn += 1;
                }
                None => {
                    println!(
                        "missing {:<28} {d} {p} {}: not in the report",
                        t.id, t.metric
                    );
                    missing += 1;
                }
            }
        }
    }
    println!("balance-check: {pass} pass, {warn} warn, {missing} missing, {skip} skip");
    Ok(!strict || (warn == 0 && missing == 0))
}

/// Every numeric leaf of a report by path, except the wall-clock fields.
fn leaves(v: &Value, prefix: &str, out: &mut BTreeMap<String, f64>) {
    match v {
        Value::Object(map) => {
            for (k, v) in map {
                if prefix.is_empty() && (k == "elapsed_wall_ms" || k == "seed_base" || k == "runs")
                {
                    continue;
                }
                let path = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                leaves(v, &path, out);
            }
        }
        Value::Number(n) => {
            if let Some(f) = n.as_f64() {
                out.insert(prefix.to_owned(), f);
            }
        }
        _ => {}
    }
}

/// `balance-diff A B [--targets FILE] [--content DIR]` (`[TEST-053]`):
/// per metric, A, B, the delta, and B's target band if one names it.
pub(crate) fn diff(args: &[String]) -> Result<()> {
    let mut targets = PathBuf::from("balance/targets.json");
    let mut content = PathBuf::from("content/base");
    let mut files = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--targets" => targets = PathBuf::from(it.next().context("`--targets` needs a value")?),
            "--content" => content = PathBuf::from(it.next().context("`--content` needs a value")?),
            flag if flag.starts_with('-') => bail!("balance-diff: unknown flag `{flag}`\n{USAGE}"),
            file => files.push(PathBuf::from(file)),
        }
    }
    let [a, b] = files.as_slice() else {
        bail!("balance-diff: expected two reports\n{USAGE}");
    };
    let (ra, rb) = (read_report(a)?, read_report(b)?);
    let targets = if targets.is_file() {
        read_targets(&targets)?
    } else {
        Vec::new()
    };
    let db = load_content(&content)?;
    let mut la = BTreeMap::new();
    let mut lb = BTreeMap::new();
    leaves(&ra, "", &mut la);
    leaves(&rb, "", &mut lb);
    let bands: Vec<&Target> = targets
        .iter()
        .filter(|t| {
            t.exact.is_none()
                && t.baseline.is_none()
                && matches(t.dungeon.as_deref(), rb["dungeon"].as_str().unwrap_or(""))
                && matches(t.preset.as_deref(), rb["party_spec"].as_str().unwrap_or(""))
        })
        .collect();
    println!(
        "a: {} ({} {}, {} runs)",
        a.display(),
        ra["dungeon"],
        ra["party_spec"],
        ra["runs"]
    );
    println!(
        "b: {} ({} {}, {} runs)",
        b.display(),
        rb["dungeon"],
        rb["party_spec"],
        rb["runs"]
    );
    println!(
        "{:<56} {:>12} {:>12} {:>12}  target",
        "metric", "a", "b", "delta"
    );
    let mut paths: Vec<&String> = la.keys().chain(lb.keys()).collect();
    paths.sort();
    paths.dedup();
    let show = |v: Option<&f64>| v.map_or("-".to_owned(), |v| format!("{v}"));
    for path in paths {
        let (va, vb) = (la.get(path), lb.get(path));
        let delta = match (va, vb) {
            (Some(x), Some(y)) => format!("{:+}", ((y - x) * 1000.0).round() / 1000.0),
            _ => "-".to_owned(),
        };
        let target = bands
            .iter()
            .find(|t| &t.metric == path)
            .map(|t| {
                let status = vb.map_or("", |v| if in_band(t, *v) { " pass" } else { " warn" });
                format!("{}{status}", band(t))
            })
            .unwrap_or_default();
        println!(
            "{path:<56} {:>12} {:>12} {delta:>12}  {target}",
            show(va),
            show(vb)
        );
    }
    // Derived target metrics are not leaves; show them too.
    for t in bands
        .iter()
        .filter(|t| !la.contains_key(&t.metric) && !lb.contains_key(&t.metric))
    {
        let (va, vb) = (metric(&ra, &t.metric, &db), metric(&rb, &t.metric, &db));
        if va.is_none() && vb.is_none() {
            continue;
        }
        let delta = match (va, vb) {
            (Some(x), Some(y)) => format!("{:+}", y - x),
            _ => "-".to_owned(),
        };
        println!(
            "{:<56} {:>12} {:>12} {delta:>12}  {}",
            t.metric,
            show(va.as_ref()),
            show(vb.as_ref()),
            band(t)
        );
    }
    Ok(())
}

/// `balance-verify REPORT [--presets DIR] [--content DIR] [--jobs N]`
/// (`[TEST-052]`): re-runs the report's simulation from its recorded
/// `(content hash, dungeon, party_spec, modifiers, runs, seed_base)` and
/// compares everything but `generated` and `elapsed_wall_ms`. Exit 1 on
/// a difference or when the content or the preset (`party_spec_hash`) has
/// changed since.
pub(crate) fn verify(args: &[String]) -> ExitCode {
    match verify_inner(args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(err) => {
            eprintln!("idle-headless: {err:#}");
            ExitCode::from(EXIT_USAGE)
        }
    }
}

fn verify_inner(args: &[String]) -> Result<bool> {
    let mut presets = PathBuf::from("balance/presets");
    let mut content = PathBuf::from("content/base");
    let mut jobs = std::thread::available_parallelism().map_or(1, usize::from);
    let mut file = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--presets" => presets = PathBuf::from(it.next().context("`--presets` needs a value")?),
            "--content" => content = PathBuf::from(it.next().context("`--content` needs a value")?),
            "--jobs" => jobs = it.next().context("`--jobs` needs a value")?.parse()?,
            flag if flag.starts_with('-') => {
                bail!("balance-verify: unknown flag `{flag}`\n{USAGE}")
            }
            f if file.is_none() => file = Some(PathBuf::from(f)),
            _ => bail!("balance-verify: expected one REPORT\n{USAGE}"),
        }
    }
    let file = file.with_context(|| format!("balance-verify: expected one REPORT\n{USAGE}"))?;
    let text =
        std::fs::read_to_string(&file).with_context(|| format!("reading {}", file.display()))?;
    let recorded: Report =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", file.display()))?;
    let db = load_content(&content)?;
    let hash = idle_sim::replay::content_hash(&db);
    if recorded.content.hash != hash {
        println!(
            "stale: {} was made with content {}, the pack is now {hash}",
            file.display(),
            recorded.content.hash
        );
        return Ok(false);
    }
    let preset = find_preset(&recorded.party_spec, &presets)?;
    let now = preset_hash(&preset);
    if recorded.party_spec_hash.as_deref() != Some(now.as_str()) {
        println!(
            "stale: {} was made with preset {} {}, the preset is now {now}",
            file.display(),
            recorded.party_spec,
            recorded
                .party_spec_hash
                .as_deref()
                .unwrap_or("(not recorded)")
        );
        return Ok(false);
    }
    let setup = Setup::new(
        db,
        &recorded.dungeon,
        preset,
        recorded.modifiers.first().map(String::as_str),
        recorded.runs,
        recorded.seed_base,
    )?;
    let (mut again, _) = simulate_report(&setup, jobs)?;
    again.generated.clone_from(&recorded.generated);
    again.elapsed_wall_ms = recorded.elapsed_wall_ms;
    if again == recorded {
        println!("verified: {} reproduces exactly", file.display());
        return Ok(true);
    }
    let (mut a, mut b) = (BTreeMap::new(), BTreeMap::new());
    leaves(&serde_json::to_value(&recorded)?, "", &mut a);
    leaves(&serde_json::to_value(&again)?, "", &mut b);
    println!("mismatch: {} does not reproduce:", file.display());
    let mut paths: Vec<&String> = a.keys().chain(b.keys()).collect();
    paths.sort();
    paths.dedup();
    for p in paths {
        if a.get(p) != b.get(p) {
            println!("  {p}: recorded {:?}, now {:?}", a.get(p), b.get(p));
        }
    }
    Ok(false)
}
