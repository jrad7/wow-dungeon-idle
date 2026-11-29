//! Loading a content pack: spec 09 §3 and §5 (`[CONTENT-001]`–`[CONTENT-003]`,
//! `[CONTENT-020]`, `[CONTENT-021]`, `[ARCH-011]`).
//!
//! Stages: parse every file (one error per bad item, with its field path),
//! index ids per kind applying `overrides/` and pack layering, resolve every
//! reference, check the per-kind invariants (`validate`), then freeze into a
//! [`ContentDb`] with a `content_hash`. Any error rejects the whole pack and
//! every error found is returned (`[ARCH-011]`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::abilities::{AbilityDef, AuraDef};
use crate::classes::ClassDef;
use crate::combat::GambitListDef;
use crate::db::{
    ContentDb, ContentHash, PartialTuning, Table, Tables, Tuning, for_each_table_kind,
};
use crate::error::{ContentError, Diagnostics, Severity};
use crate::file::{DefKind, PackManifest};
use crate::guild::{NamesDef, RaceDef, TraitDef};
use crate::missions::MissionDef;
use crate::policy::PolicyDef;
use crate::progression::{ItemDef, LootTableDef, TalentDef};
use crate::run::{BoonDef, CreatureDef, DungeonDef, EventDef, ModifierDef, PackDef};
use crate::tuning::TuningDef;

/// The highest `pack.json` `min_sim_version` this build accepts (spec 09
/// §9). Bump it when the sim gains a feature content can depend on.
pub const SIM_VERSION: u32 = 1;

/// The manifest file at a pack's root (not a content file, `[CONTENT-001]`).
pub const MANIFEST: &str = "pack.json";

/// Raw spawn dumps: exporter output for path authoring, never loaded.
const SPAWNS_DIR: &str = "generated/spawns/";
const GENERATED_DIR: &str = "generated/";
const OVERRIDES_DIR: &str = "overrides/";
/// Presentation-only waypoint files (`kind: path`, spec 09 change log).
const PATH_KIND: &str = "path";

/// One pack's files: paths relative to the pack root with `/` separators,
/// and their bytes.
#[derive(Clone, Copy, Debug)]
pub struct PackSource<'a> {
    /// Shown before each file path in diagnostics (`base/races.json`);
    /// may be empty.
    pub name: &'a str,
    pub files: &'a [(&'a str, &'a [u8])],
}

/// Loads one pack from in-memory files (the wasm path: fetched files).
pub fn load_bytes(files: &[(&str, &[u8])]) -> Result<ContentDb, Vec<ContentError>> {
    load_layers(&[PackSource { name: "", files }])
}

/// Loads one pack directory (`content/base`).
pub fn load_dir(path: impl AsRef<Path>) -> Result<ContentDb, Vec<ContentError>> {
    load_dirs(&[path.as_ref()])
}

/// Loads packs layered in order: a later pack replaces an earlier pack's
/// definition with the same id (`[CONTENT-003]`).
pub fn load_dirs(paths: &[&Path]) -> Result<ContentDb, Vec<ContentError>> {
    let mut diags = Diagnostics::default();
    let mut owned: Vec<(String, OwnedFiles)> = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let mut files = Vec::new();
        read_tree(path, path, &name, &mut files, &mut diags);
        owned.push((name, files));
    }
    let borrowed: Vec<Vec<(&str, &[u8])>> = owned
        .iter()
        .map(|(_, files)| {
            files
                .iter()
                .map(|(p, b)| (p.as_str(), b.as_slice()))
                .collect()
        })
        .collect();
    let layers: Vec<PackSource<'_>> = owned
        .iter()
        .zip(&borrowed)
        .map(|((name, _), files)| PackSource { name, files })
        .collect();
    load_with(&layers, diags)
}

/// Loads packs from memory, layered in order (`[CONTENT-003]`).
pub fn load_layers(layers: &[PackSource<'_>]) -> Result<ContentDb, Vec<ContentError>> {
    load_with(layers, Diagnostics::default())
}

/// A pack read from disk: `(path relative to the root, bytes)`.
type OwnedFiles = Vec<(String, Vec<u8>)>;

/// Reads every file under `dir` (sorted, so diagnostics are in a stable
/// order) as `(path relative to root, bytes)`.
fn read_tree(root: &Path, dir: &Path, name: &str, out: &mut OwnedFiles, diags: &mut Diagnostics) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            let shown = display_path(name, &relative(root, dir));
            diags.push(
                Severity::Error,
                &shown,
                None,
                None,
                format!("cannot read directory: {err}"),
            );
            return;
        }
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        let rel = relative(root, &path);
        if path.is_dir() {
            read_tree(root, &path, name, out, diags);
        } else {
            match std::fs::read(&path) {
                Ok(bytes) => out.push((rel, bytes)),
                Err(err) => diags.push(
                    Severity::Error,
                    &display_path(name, &rel),
                    None,
                    None,
                    format!("cannot read file: {err}"),
                ),
            }
        }
    }
}

fn relative(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn display_path(pack: &str, path: &str) -> String {
    match (pack.is_empty(), path.is_empty()) {
        (true, _) => path.to_owned(),
        (false, true) => pack.to_owned(),
        (false, false) => format!("{pack}/{path}"),
    }
}

/// Where in its pack a definition was written (`[CONTENT-002]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Authored,
    Generated,
    Override,
}

impl Origin {
    fn of(path: &str) -> Self {
        if path.starts_with(OVERRIDES_DIR) {
            Origin::Override
        } else if path.starts_with(GENERATED_DIR) {
            Origin::Generated
        } else {
            Origin::Authored
        }
    }
}

/// A parsed definition and where it came from.
struct Entry<T> {
    def: T,
    file: String,
    origin: Origin,
    layer: usize,
}

/// Per-file context while parsing.
struct FileCtx<'a> {
    shown: &'a str,
    origin: Origin,
    layer: usize,
}

/// Results of the parse stage shared by later stages.
#[derive(Default)]
pub(crate) struct Staging {
    /// Ids of items that failed to parse; references to them are not
    /// reported again as missing.
    pub(crate) broken: BTreeSet<String>,
    /// The file (as shown in diagnostics) of every winning definition.
    pub(crate) origins: BTreeMap<String, String>,
}

impl Staging {
    pub(crate) fn file_of(&self, id: &str) -> &str {
        self.origins.get(id).map_or("?", String::as_str)
    }
}

fn parse_items<T: DeserializeOwned + DefKind>(
    out: &mut Vec<Entry<T>>,
    items: Vec<Value>,
    ctx: &FileCtx<'_>,
    staging: &mut Staging,
    diags: &mut Diagnostics,
) {
    for (i, item) in items.into_iter().enumerate() {
        let id_hint = item.get("id").and_then(Value::as_str).map(str::to_owned);
        match serde_path_to_error::deserialize::<_, T>(item) {
            Ok(def) => out.push(Entry {
                def,
                file: ctx.shown.to_owned(),
                origin: ctx.origin,
                layer: ctx.layer,
            }),
            Err(err) => {
                let path = err.path().to_string();
                let field = if path == "." { None } else { Some(path) };
                let shown_id = id_hint.clone().unwrap_or_else(|| format!("items[{i}]"));
                diags.push(
                    Severity::Error,
                    ctx.shown,
                    Some(&shown_id),
                    field,
                    err.into_inner().to_string(),
                );
                if let Some(id) = id_hint {
                    staging.broken.insert(id);
                }
            }
        }
    }
}

macro_rules! make_staged {
    ($($field:ident: $marker:ident => $def:ty;)*) => {
        /// Everything parsed, per kind, in file order.
        #[derive(Default)]
        struct Staged {
            $($field: Vec<Entry<$def>>,)*
            tuning: Vec<Entry<TuningDef>>,
        }

        impl Staged {
            /// Parses `items` as `kind`; `false` if the kind is unknown.
            fn stage(
                &mut self,
                kind: &str,
                items: Vec<Value>,
                ctx: &FileCtx<'_>,
                staging: &mut Staging,
                diags: &mut Diagnostics,
            ) -> bool {
                $(
                    if kind == <$def as DefKind>::KIND {
                        parse_items(&mut self.$field, items, ctx, staging, diags);
                        return true;
                    }
                )*
                if kind == TuningDef::KIND {
                    parse_items(&mut self.tuning, items, ctx, staging, diags);
                    return true;
                }
                false
            }

            /// Index stage: one winner per id ([CONTENT-002], [CONTENT-003]).
            fn index(
                self,
                base: &str,
                staging: &mut Staging,
                diags: &mut Diagnostics,
            ) -> (Tables, PartialTuning) {
                let mut tables = Tables {
                    $($field: Table::from_sorted(pick_winners(self.$field, staging, diags)),)*
                    specs: Table::from_sorted(BTreeMap::new()),
                    spec_class: Vec::new(),
                };
                (tables.specs, tables.spec_class) = spec_table(&tables.classes, staging, diags);
                let tuning = tuning_set(pick_winners(self.tuning, staging, diags), base, staging, diags);
                (tables, tuning)
            }
        }
    };
}
for_each_table_kind!(make_staged);

fn load_with(
    layers: &[PackSource<'_>],
    mut diags: Diagnostics,
) -> Result<ContentDb, Vec<ContentError>> {
    let mut staged = Staged::default();
    let mut staging = Staging::default();
    let mut packs = Vec::new();
    for (layer, pack) in layers.iter().enumerate() {
        let mut manifest = None;
        for &(path, bytes) in pack.files {
            let shown = display_path(pack.name, path);
            if path == MANIFEST {
                manifest = parse_manifest(&shown, bytes, &mut diags);
                continue;
            }
            // [CONTENT-001] every *.json except spawns and pack.json.
            if !path.ends_with(".json") || path.starts_with(SPAWNS_DIR) {
                continue;
            }
            let ctx = FileCtx {
                shown: &shown,
                origin: Origin::of(path),
                layer,
            };
            parse_file(bytes, &ctx, &mut staged, &mut staging, &mut diags);
        }
        match manifest {
            Some(m) => packs.push(m),
            None if diags
                .list
                .iter()
                .any(|d| d.file == display_path(pack.name, MANIFEST)) => {}
            None => diags.push(
                Severity::Error,
                &display_path(pack.name, MANIFEST),
                None,
                None,
                "pack has no pack.json",
            ),
        }
    }

    let base = layers.first().map_or("", |p| p.name);
    let (tables, tuning) = staged.index(base, &mut staging, &mut diags);
    crate::validate::check(&tables, &tuning, &staging, &mut diags);

    let mut list = diags.list;
    if list.iter().any(ContentError::is_error) {
        return Err(list);
    }
    let Some(tuning) = tuning.complete() else {
        return Err(list);
    };
    let hash = content_hash(&tables, &tuning);
    list.sort_by(|a, b| (&a.file, &a.id).cmp(&(&b.file, &b.id)));
    Ok(ContentDb {
        tables,
        tuning,
        packs,
        hash,
        warnings: list,
    })
}

fn parse_manifest(shown: &str, bytes: &[u8], diags: &mut Diagnostics) -> Option<PackManifest> {
    let manifest: PackManifest = match serde_json::from_slice::<Value>(bytes)
        .map_err(|e| (None, e.to_string()))
        .and_then(|v| {
            serde_path_to_error::deserialize(v).map_err(|e| {
                let path = e.path().to_string();
                let field = if path == "." { None } else { Some(path) };
                (field, e.into_inner().to_string())
            })
        }) {
        Ok(m) => m,
        Err((field, message)) => {
            diags.push(Severity::Error, shown, None, field, message);
            return None;
        }
    };
    if manifest.min_sim_version > SIM_VERSION {
        diags.push(
            Severity::Error,
            shown,
            None,
            Some("min_sim_version".into()),
            format!(
                "pack needs sim version {}, this build is {SIM_VERSION}",
                manifest.min_sim_version
            ),
        );
    }
    Some(manifest)
}

/// Parses one content file's `{ kind, items }` envelope, then each item.
fn parse_file(
    bytes: &[u8],
    ctx: &FileCtx<'_>,
    staged: &mut Staged,
    staging: &mut Staging,
    diags: &mut Diagnostics,
) {
    let value: Value = match serde_json::from_slice(bytes) {
        Ok(v) => v,
        Err(e) => return file_err(diags, ctx.shown, None, format!("invalid JSON: {e}")),
    };
    let Value::Object(mut obj) = value else {
        return file_err(
            diags,
            ctx.shown,
            None,
            "a content file is an object `{ kind, items }`".into(),
        );
    };
    let kind = match obj.remove("kind") {
        Some(Value::String(kind)) => kind,
        Some(_) => {
            return file_err(
                diags,
                ctx.shown,
                Some("kind"),
                "`kind` must be a string".into(),
            );
        }
        None => return file_err(diags, ctx.shown, None, "missing `kind`".into()),
    };
    if kind == PATH_KIND {
        return;
    }
    let items = match obj.remove("items") {
        Some(Value::Array(items)) => items,
        Some(_) => {
            return file_err(
                diags,
                ctx.shown,
                Some("items"),
                "`items` must be an array".into(),
            );
        }
        None => return file_err(diags, ctx.shown, None, "missing `items`".into()),
    };
    for extra in obj.keys() {
        file_err(
            diags,
            ctx.shown,
            Some(extra),
            format!("unknown top-level field `{extra}`; expected `kind` and `items`"),
        );
    }
    if !staged.stage(&kind, items, ctx, staging, diags) {
        file_err(
            diags,
            ctx.shown,
            Some("kind"),
            format!("unknown content kind `{kind}`"),
        );
    }
}

/// An error about a whole content file (its envelope). Each call site is
/// its own diagnostic site for the coverage test (task 1.1.11).
#[cfg_attr(test, track_caller)]
fn file_err(diags: &mut Diagnostics, shown: &str, field: Option<&str>, msg: String) {
    diags.push(Severity::Error, shown, None, field.map(str::to_owned), msg);
}

/// Picks one definition per id. Within a pack, an `overrides/` definition
/// replaces a `generated/` one and any other repeat is an error
/// (`[CONTENT-002]`); a later pack replaces an earlier one (`[CONTENT-003]`).
fn pick_winners<T: DefKind>(
    entries: Vec<Entry<T>>,
    staging: &mut Staging,
    diags: &mut Diagnostics,
) -> BTreeMap<String, T> {
    let mut by_id: BTreeMap<String, Vec<Entry<T>>> = BTreeMap::new();
    for e in entries {
        by_id.entry(e.def.id_str().to_owned()).or_default().push(e);
    }
    let mut winners = BTreeMap::new();
    for (id, mut group) in by_id {
        group.sort_by_key(|e| e.layer);
        let mut winner: Option<Entry<T>> = None;
        while !group.is_empty() {
            let layer = group[0].layer;
            let split = group
                .iter()
                .position(|e| e.layer != layer)
                .unwrap_or(group.len());
            let rest = group.split_off(split);
            let in_layer = std::mem::replace(&mut group, rest);
            winner = Some(pick_in_layer(&id, in_layer, diags));
        }
        if let Some(w) = winner {
            staging.origins.insert(id.clone(), w.file);
            winners.insert(id, w.def);
        }
    }
    winners
}

fn pick_in_layer<T>(id: &str, in_layer: Vec<Entry<T>>, diags: &mut Diagnostics) -> Entry<T> {
    let files = |pred: &dyn Fn(Origin) -> bool| -> Vec<String> {
        in_layer
            .iter()
            .filter(|e| pred(e.origin))
            .map(|e| e.file.clone())
            .collect()
    };
    let overrides = files(&|o| o == Origin::Override);
    let others = files(&|o| o != Origin::Override);
    let authored = files(&|o| o == Origin::Authored);
    let first = &in_layer[0].file;
    if overrides.len() > 1 {
        diags.push(
            Severity::Error,
            first,
            Some(id),
            None,
            format!(
                "defined in more than one overrides/ file: {}",
                overrides.join(", ")
            ),
        );
    }
    if others.len() > 1 {
        diags.push(
            Severity::Error,
            first,
            Some(id),
            None,
            format!("defined more than once: {}", others.join(", ")),
        );
    } else if !overrides.is_empty() && !authored.is_empty() {
        diags.push(
            Severity::Error,
            &overrides[0],
            Some(id),
            None,
            format!(
                "overrides/ may only replace a generated/ definition; also defined in {}",
                authored.join(", ")
            ),
        );
    }
    let pos = in_layer
        .iter()
        .position(|e| e.origin == Origin::Override)
        .unwrap_or(0);
    in_layer
        .into_iter()
        .nth(pos)
        .unwrap_or_else(|| unreachable!("non-empty layer group"))
}

/// Specs live inline in classes; index them as their own kind.
fn spec_table(
    classes: &Table<crate::id::kind::Class>,
    staging: &mut Staging,
    diags: &mut Diagnostics,
) -> (Table<crate::id::kind::Spec>, Vec<crate::key::ClassKey>) {
    let mut specs = BTreeMap::new();
    let mut owner: BTreeMap<String, (crate::key::ClassKey, String)> = BTreeMap::new();
    for (class_key, class) in classes.iter() {
        let class_id = classes.id_of(class_key).to_owned();
        let file = staging.file_of(&class_id).to_owned();
        for (i, spec) in class.specs.iter().enumerate() {
            let id = spec.id.as_str().to_owned();
            if let Some((_, other)) = owner.get(&id) {
                diags.push(
                    Severity::Error,
                    &file,
                    Some(&class_id),
                    Some(format!("specs[{i}].id")),
                    format!("spec `{id}` is also defined by {other}"),
                );
                continue;
            }
            owner.insert(id.clone(), (class_key, class_id.clone()));
            staging.origins.insert(id.clone(), file.clone());
            specs.insert(id, spec.clone());
        }
    }
    let spec_class = owner.values().map(|(k, _)| *k).collect();
    (Table::from_sorted(specs), spec_class)
}

/// `[CONTENT-001]`/spec 09 §9: every tuning table exactly once. A missing
/// table is reported against the first (base) pack, unless it failed to
/// parse, which was already reported.
fn tuning_set(
    tables: BTreeMap<String, TuningDef>,
    base: &str,
    staging: &Staging,
    diags: &mut Diagnostics,
) -> PartialTuning {
    let mut set = PartialTuning::default();
    for (_, def) in tables {
        match def {
            TuningDef::Combat(t) => set.combat = Some(t),
            TuningDef::Progression(t) => set.progression = Some(t),
            TuningDef::Guild(t) => set.guild = Some(t),
            TuningDef::Run(t) => set.run = Some(t),
            TuningDef::StatConversion(t) => set.stat_conversion = Some(t),
            TuningDef::Loot(t) => set.loot = Some(t),
            TuningDef::Tags(t) => set.tags = Some(t),
            TuningDef::Save(t) => set.save = Some(t),
            TuningDef::GearPresets(t) => set.gear_presets = Some(t),
            TuningDef::Abilities(t) => set.abilities = Some(t),
        }
    }
    let present = [
        set.combat.is_some(),
        set.progression.is_some(),
        set.guild.is_some(),
        set.run.is_some(),
        set.stat_conversion.is_some(),
        set.loot.is_some(),
        set.tags.is_some(),
        set.save.is_some(),
        set.gear_presets.is_some(),
        set.abilities.is_some(),
    ];
    for (id, present) in TuningDef::IDS.iter().zip(present) {
        if !present && !staging.broken.contains(*id) {
            let file = display_path(base, &format!("tuning/{}.json", &id["tuning:".len()..]));
            diags.push(
                Severity::Error,
                &file,
                Some(id),
                None,
                "missing tuning table",
            );
        }
    }
    set
}

/// blake3 over canonical JSON: kinds in a fixed order, definitions in key
/// order, object keys sorted, compact. Each item's `source` and `notes` are
/// left out (`[CONTENT-012]`: the sim ignores them, so editing them must
/// not make replays stale).
fn content_hash(tables: &Tables, tuning: &Tuning) -> ContentHash {
    let mut hasher = blake3::Hasher::new();
    let mut buf = Vec::new();
    let mut add = |kind: &str, defs: Vec<Value>| {
        buf.clear();
        buf.extend_from_slice(kind.as_bytes());
        buf.push(b'\n');
        for mut def in defs {
            strip_provenance(&mut def);
            if let Some(Value::Array(specs)) = def.get_mut("specs") {
                specs.iter_mut().for_each(strip_provenance);
            }
            canonical(&def, &mut buf);
            buf.push(b'\n');
        }
        hasher.update(&buf);
    };
    macro_rules! hash_tables {
        ($($field:ident: $marker:ident => $def:ty;)*) => {
            $(
                add(
                    <$def as DefKind>::KIND,
                    tables.$field.iter().map(|(_, d)| to_value(d)).collect(),
                );
            )*
        };
    }
    for_each_table_kind!(hash_tables);
    add(
        TuningDef::KIND,
        vec![
            to_value(&TuningDef::Combat(tuning.combat.clone())),
            to_value(&TuningDef::Progression(tuning.progression.clone())),
            to_value(&TuningDef::Guild(tuning.guild.clone())),
            to_value(&TuningDef::Run(tuning.run.clone())),
            to_value(&TuningDef::StatConversion(tuning.stat_conversion.clone())),
            to_value(&TuningDef::Loot(tuning.loot.clone())),
            to_value(&TuningDef::Tags(tuning.tags.clone())),
            to_value(&TuningDef::Save(tuning.save.clone())),
            to_value(&TuningDef::GearPresets(tuning.gear_presets.clone())),
            to_value(&TuningDef::Abilities(tuning.abilities.clone())),
        ],
    );
    ContentHash(*hasher.finalize().as_bytes())
}

fn to_value(def: &impl serde::Serialize) -> Value {
    // Content types serialize to JSON with string keys only, so this
    // cannot fail; a `null` would still hash deterministically.
    serde_json::to_value(def).unwrap_or(Value::Null)
}

fn strip_provenance(def: &mut Value) {
    if let Value::Object(map) = def {
        map.remove("source");
        map.remove("notes");
    }
}

/// Compact JSON with object keys sorted, independent of serde_json's
/// `preserve_order` feature.
fn canonical(value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        Value::Number(n) => out.extend_from_slice(n.to_string().as_bytes()),
        Value::String(s) => out.extend_from_slice(Value::String(s.clone()).to_string().as_bytes()),
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                canonical(item, out);
            }
            out.push(b']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push(b'{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                canonical(&Value::String(key.clone()), out);
                out.push(b':');
                canonical(&map[key], out);
            }
            out.push(b'}');
        }
    }
}
