//! The planned output and the only code that writes it. Implements spec 09 §3
//! and [CONTENT-030], [CONTENT-031].
//!
//! A file's path is built from two enums and nothing else, so no value read from
//! the dump or an input file can reach a path, and the path can only be
//! `<pack>/generated/<section>/<dungeon>.json`. [`GeneratedDir`] also refuses
//! symlinks, the one way a path like that could still leave the pack.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;

use crate::json::Json;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dungeon {
    RagefireChasm,
    WailingCaverns,
    Deadmines,
}

impl Dungeon {
    pub const ALL: [Self; 3] = [Self::RagefireChasm, Self::WailingCaverns, Self::Deadmines];

    pub fn slug(self) -> &'static str {
        match self {
            Self::RagefireChasm => "ragefire_chasm",
            Self::WailingCaverns => "wailing_caverns",
            Self::Deadmines => "deadmines",
        }
    }

    /// The vmangos `map` id (spec 09 §6).
    pub fn map_id(self) -> i64 {
        match self {
            Self::RagefireChasm => 389,
            Self::WailingCaverns => 43,
            Self::Deadmines => 36,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Creatures,
    Items,
    Loot,
    Spawns,
}

impl Section {
    pub const ALL: [Self; 4] = [Self::Creatures, Self::Items, Self::Loot, Self::Spawns];

    fn folder(self) -> &'static str {
        match self {
            Self::Creatures => "creatures",
            Self::Items => "items",
            Self::Loot => "loot",
            Self::Spawns => "spawns",
        }
    }

    /// The file's `kind` ([CONTENT-010]).
    fn kind(self) -> &'static str {
        match self {
            Self::Creatures => "creature",
            Self::Items => "item",
            Self::Loot => "loot",
            Self::Spawns => "spawn",
        }
    }
}

/// A file's path relative to `generated/`.
pub fn relative_path(section: Section, dungeon: Dungeon) -> PathBuf {
    Path::new(section.folder()).join(format!("{}.json", dungeon.slug()))
}

/// The files an export will produce.
#[derive(Debug, Default)]
pub struct Plan {
    files: BTreeMap<(Section, Dungeon), BTreeMap<String, Json>>,
}

impl Plan {
    /// Adds an item, keyed by its string `id`. A repeated id is an error: one
    /// would otherwise silently replace the other.
    pub fn add(&mut self, section: Section, dungeon: Dungeon, item: Json) -> Result<()> {
        let Some(Json::Str(id)) = item.get("id") else {
            bail!("an item for {} has no string id", section.folder());
        };
        let id = id.clone();
        let items = self.files.entry((section, dungeon)).or_default();
        ensure!(
            items.insert(id.clone(), item).is_none(),
            "{id} is exported twice into {}",
            relative_path(section, dungeon).display()
        );
        Ok(())
    }

    /// Takes these dungeons' files out of the plan, except spawns, which the loader skips
    /// so they cannot collide ([CONTENT-001], [CONTENT-002]). Returns each file taken,
    /// by path relative to `generated/`, with how many items it held.
    pub fn hold_back(&mut self, dungeons: &BTreeSet<Dungeon>) -> Vec<(PathBuf, usize)> {
        let mut held = Vec::new();
        self.files.retain(|&(section, dungeon), items| {
            let keep = section == Section::Spawns || !dungeons.contains(&dungeon);
            if !keep {
                held.push((relative_path(section, dungeon), items.len()));
            }
            keep
        });
        held
    }

    /// How many items each planned file holds, by path relative to `generated/`.
    pub fn counts(&self) -> BTreeMap<PathBuf, usize> {
        self.files
            .iter()
            .map(|(&(section, dungeon), items)| (relative_path(section, dungeon), items.len()))
            .collect()
    }

    /// Every planned file, by path relative to `generated/`, with its items
    /// sorted by id ([CONTENT-030]).
    pub fn render(&self) -> BTreeMap<PathBuf, String> {
        self.files
            .iter()
            .map(|(&(section, dungeon), items)| {
                let document = Json::object([
                    ("kind", Json::str(section.kind())),
                    ("items", Json::Array(items.values().cloned().collect())),
                ]);
                (relative_path(section, dungeon), document.to_document())
            })
            .collect()
    }
}

/// One way the files on disk differ from a plan.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Difference {
    Missing(PathBuf),
    Changed(PathBuf),
    /// On disk, not planned. Only `.json` files count: the loader reads no others.
    Stale(PathBuf),
}

/// `<pack>/generated/`, the only directory the exporter touches.
#[derive(Debug)]
pub struct GeneratedDir {
    root: PathBuf,
}

impl GeneratedDir {
    /// `pack` must be a content pack, so a wrong path fails instead of growing a
    /// `generated/` somewhere.
    pub fn new(pack: &Path) -> Result<Self> {
        ensure!(
            pack.join("pack.json").is_file(),
            "{} is not a content pack: it has no pack.json",
            pack.display()
        );
        let root = pack.join("generated");
        refuse_symlink(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Makes the directory hold exactly `plan`: planned files written, other
    /// `.json` files deleted. Returns what it changed.
    pub fn commit(&self, plan: &Plan) -> Result<Vec<Difference>> {
        let rendered = plan.render();
        let differences = self.compare(&rendered)?;
        for difference in &differences {
            match difference {
                Difference::Missing(path) | Difference::Changed(path) => {
                    let full = self.root.join(path);
                    let parent = full
                        .parent()
                        .ok_or_else(|| anyhow!("{} has no parent", full.display()))?;
                    fs::create_dir_all(parent)
                        .with_context(|| format!("creating {}", parent.display()))?;
                    fs::write(&full, &rendered[path])
                        .with_context(|| format!("writing {}", full.display()))?;
                }
                Difference::Stale(path) => {
                    let full = self.root.join(path);
                    fs::remove_file(&full)
                        .with_context(|| format!("removing {}", full.display()))?;
                }
            }
        }
        Ok(differences)
    }

    /// What [`Self::commit`] would change. Writes nothing.
    pub fn check(&self, plan: &Plan) -> Result<Vec<Difference>> {
        self.compare(&plan.render())
    }

    fn compare(&self, rendered: &BTreeMap<PathBuf, String>) -> Result<Vec<Difference>> {
        let mut on_disk = BTreeSet::new();
        if self.root.exists() {
            collect_json(&self.root, Path::new(""), &mut on_disk)?;
        }
        let mut differences = Vec::new();
        for (path, bytes) in rendered {
            if !on_disk.contains(path) {
                differences.push(Difference::Missing(path.clone()));
            } else if fs::read(self.root.join(path))
                .with_context(|| format!("reading {}", path.display()))?
                != bytes.as_bytes()
            {
                differences.push(Difference::Changed(path.clone()));
            }
        }
        for path in on_disk {
            if !rendered.contains_key(&path) {
                differences.push(Difference::Stale(path));
            }
        }
        differences.sort();
        Ok(differences)
    }
}

/// The `--report` file. It must stand outside the pack: under `generated/` it would
/// break [CONTENT-031], and anywhere else in a pack a `.json` name would be loaded as
/// content ([CONTENT-001]).
#[derive(Debug)]
pub struct ReportFile {
    path: PathBuf,
}

impl ReportFile {
    pub fn new(path: &Path, pack: &Path) -> Result<Self> {
        refuse_symlink(path)?;
        let parent = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let folder = fs::canonicalize(parent)
            .with_context(|| format!("the folder of report {}", path.display()))?;
        let pack = fs::canonicalize(pack).with_context(|| format!("pack {}", pack.display()))?;
        ensure!(
            !folder.starts_with(&pack),
            "report {} is inside the pack {}",
            path.display(),
            pack.display()
        );
        Ok(Self {
            path: path.to_owned(),
        })
    }

    /// Writes `text` if the file differs. Returns the change.
    pub fn commit(&self, text: &str) -> Result<Option<Difference>> {
        let difference = self.check(text)?;
        if difference.is_some() {
            fs::write(&self.path, text)
                .with_context(|| format!("writing {}", self.path.display()))?;
        }
        Ok(difference)
    }

    /// What [`Self::commit`] would change. Writes nothing.
    pub fn check(&self, text: &str) -> Result<Option<Difference>> {
        if !self.path.exists() {
            return Ok(Some(Difference::Missing(self.path.clone())));
        }
        let on_disk =
            fs::read(&self.path).with_context(|| format!("reading {}", self.path.display()))?;
        Ok((on_disk != text.as_bytes()).then(|| Difference::Changed(self.path.clone())))
    }
}

fn refuse_symlink(path: &Path) -> Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        ensure!(
            !meta.file_type().is_symlink(),
            "{} is a symlink, which could lead outside the pack",
            path.display()
        );
    }
    Ok(())
}

fn collect_json(root: &Path, relative: &Path, out: &mut BTreeSet<PathBuf>) -> Result<()> {
    let dir = root.join(relative);
    for entry in fs::read_dir(&dir).with_context(|| format!("listing {}", dir.display()))? {
        let entry = entry?;
        let path = relative.join(entry.file_name());
        refuse_symlink(&entry.path())?;
        if entry.file_type()?.is_dir() {
            collect_json(root, &path, out)?;
        } else if entry.file_name().as_encoded_bytes().ends_with(b".json") {
            // The loader's rule ([CONTENT-001]), which also takes a file named `.json`.
            out.insert(path);
        }
    }
    Ok(())
}
