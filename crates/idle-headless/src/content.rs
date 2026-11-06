//! `content stats`: what a loaded pack holds and what looks unconnected. Implements
//! spec 09 §7. It prints; it decides nothing, so a load that succeeds exits 0.
//!
//! `content index`: the list a page fetches a pack by, with the hash the pack loads to natively
//! (spec 10 §3.11, `[ARCH-064]`, task 4.4.2). A page has no folders to walk, so it reads this file,
//! fetches each name, and refuses to boot if what it loaded hashes differently.
//!
//! "Items without a slot mapping" cannot reach a loaded pack as written: `slot_kind` is
//! required, and the exporter's report lists what it skipped for having none
//! (`[PROG-030]`). What can reach one is a slot no class can fill, so that is the list.

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Result, bail};
use idle_content::id::kind;
use idle_content::progression::{ArmorType, ItemDef};
use idle_content::{AURA_UNUSED, ClassDef, ContentDb, DefOf, Kind};

const USAGE: &str =
    "usage: idle-headless content stats [PACK_DIR...] | content index PACK_DIR [--out FILE]";

/// The index's name, at the pack's root. No content file has it, and the index leaves itself out.
const INDEX: &str = "index.json";

/// Exporter output kept for path authoring, which the loader never reads (spec 09 §7), so a page
/// need not fetch it. Neither does a page fetch what is not `.json`, such as the pack's README.
const NOT_FETCHED: &str = "generated/spawns/";

/// `content stats [PACK_DIR...]`, with later packs layered over earlier ones like
/// `validate`. The default is `content/base`.
pub(crate) fn content(args: &[String]) -> Result<()> {
    let [sub, packs @ ..] = args else {
        bail!("{USAGE}");
    };
    if sub == "index" {
        return index(packs);
    }
    if sub != "stats" || packs.iter().any(|pack| pack.starts_with('-')) {
        bail!("{USAGE}");
    }
    let mut dirs: Vec<PathBuf> = packs.iter().map(PathBuf::from).collect();
    if dirs.is_empty() {
        dirs.push(PathBuf::from("content/base"));
    }

    let dirs: Vec<&Path> = dirs.iter().map(PathBuf::as_path).collect();
    let start = Instant::now();
    let db = idle_content::load_dirs(&dirs).map_err(|errors| {
        anyhow::anyhow!(
            "{} content error(s); `idle-headless validate` lists them",
            errors.iter().filter(|e| e.is_error()).count()
        )
    })?;
    let load_ms = start.elapsed().as_millis();
    print!("{}", render(&db));
    println!("load time: {load_ms} ms");
    Ok(())
}

/// Everything but the load time, which differs per run.
fn render(db: &ContentDb) -> String {
    let packs: Vec<String> = db
        .packs()
        .iter()
        .map(|p| format!("{} v{}", p.id, p.version))
        .collect();
    let mut out = format!(
        "{}, content hash {}\nwarnings: {}\ncounts:\n",
        packs.join(" + "),
        db.content_hash(),
        db.warnings().len()
    );
    for (name, count) in counts(db) {
        out.push_str(&format!("  {name}: {count}\n"));
    }
    section(&mut out, "orphaned auras", orphaned_auras(db));
    section(&mut out, "creatures without packs", packless(db));
    section(&mut out, "items no class can equip", unequippable(db));
    out
}

fn section(out: &mut String, title: &str, lines: Vec<String>) {
    out.push_str(&format!("{title} ({}):\n", lines.len()));
    for line in lines {
        out.push_str(&format!("  {line}\n"));
    }
}

fn counts(db: &ContentDb) -> Vec<(&'static str, usize)> {
    fn len<K: DefOf + Kind>(db: &ContentDb) -> (&'static str, usize) {
        (K::PREFIX, db.table::<K>().len())
    }
    vec![
        len::<kind::Ability>(db),
        len::<kind::Aura>(db),
        len::<kind::Boon>(db),
        len::<kind::Class>(db),
        len::<kind::Creature>(db),
        len::<kind::Dungeon>(db),
        len::<kind::Event>(db),
        len::<kind::GambitList>(db),
        len::<kind::Item>(db),
        len::<kind::Loot>(db),
        len::<kind::Modifier>(db),
        len::<kind::Names>(db),
        len::<kind::Pack>(db),
        len::<kind::Policy>(db),
        len::<kind::Race>(db),
        len::<kind::Spec>(db),
        len::<kind::Talent>(db),
        len::<kind::Trait>(db),
    ]
}

/// The validator's own finding ([CONTENT-023]), so the two never disagree.
fn orphaned_auras(db: &ContentDb) -> Vec<String> {
    db.warnings()
        .iter()
        .filter(|warning| warning.message == AURA_UNUSED)
        .filter_map(|warning| warning.id.clone())
        .collect()
}

/// Creatures no pack lists. One that something else refers to, such as a `Summon`, names
/// what does; one with nothing after it can never appear in a fight.
fn packless(db: &ContentDb) -> Vec<String> {
    let referrers = db.referrers::<kind::Creature>();
    db.table::<kind::Creature>()
        .ids()
        .filter_map(|id| {
            let from = referrers.get(id);
            let is_pack = |referrer: &&String| referrer.starts_with("pack:");
            if from.is_some_and(|from| from.iter().any(|r| is_pack(&r))) {
                return None;
            }
            Some(match from {
                Some(from) => format!(
                    "{id}: used by {}",
                    from.iter().cloned().collect::<Vec<_>>().join(", ")
                ),
                None => id.to_owned(),
            })
        })
        .collect()
}

/// Equipment that fails `[PROG-021]`'s type and mask rules for every class. A consumable
/// is never equipment, so it is left out.
fn unequippable(db: &ContentDb) -> Vec<String> {
    let classes: Vec<&ClassDef> = db
        .table::<kind::Class>()
        .iter()
        .map(|(_, class)| class)
        .collect();
    db.table::<kind::Item>()
        .iter()
        .filter(|(_, item)| item.on_use_aura.is_none())
        .filter(|(_, item)| !classes.iter().any(|class| usable(item, class)))
        .map(|(_, item)| item.id.as_str().to_owned())
        .collect()
}

/// `content index PACK_DIR [--out FILE]`: `{"content_hash", "files"}`, files relative to the pack's
/// root with `/` between folders, sorted. Printed, or written to FILE.
fn index(args: &[String]) -> Result<()> {
    let (dir, out) = match args {
        [dir] => (dir, None),
        [dir, flag, file] if flag == "--out" => (dir, Some(file)),
        _ => bail!("{USAGE}"),
    };
    let dir = Path::new(dir);
    let db = idle_content::load_dir(dir).map_err(|errors| {
        anyhow::anyhow!(
            "{}: {} content error(s); `idle-headless validate` lists them",
            dir.display(),
            errors.iter().filter(|e| e.is_error()).count()
        )
    })?;
    let text = index_json(&db.content_hash().to_hex(), &fetched_files(dir)?)?;
    match out {
        Some(file) => std::fs::write(file, text)
            .map_err(|error| anyhow::anyhow!("writing {file}: {error}"))?,
        None => print!("{text}"),
    }
    Ok(())
}

/// What a page fetches of the pack at `dir`, sorted.
fn fetched_files(dir: &Path) -> Result<Vec<String>> {
    let mut files = Vec::new();
    list(dir, dir, &mut files)?;
    // [CONTENT-001] The loader reads `*.json` and nothing else, so a README stays behind.
    files.retain(|file| file != INDEX && file.ends_with(".json") && !file.starts_with(NOT_FETCHED));
    files.sort();
    Ok(files)
}

fn index_json(hash: &str, files: &[String]) -> Result<String> {
    let value = serde_json::json!({ "content_hash": hash, "files": files });
    Ok(format!("{}\n", serde_json::to_string_pretty(&value)?))
}

/// Every file under `dir`, relative to `root`.
fn list(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<()> {
    let entries =
        std::fs::read_dir(dir).map_err(|error| anyhow::anyhow!("{}: {error}", dir.display()))?;
    for entry in entries {
        let path = entry?.path();
        if path.is_dir() {
            list(root, &path, out)?;
        } else if let Ok(relative) = path.strip_prefix(root) {
            let parts: Vec<String> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            out.push(parts.join("/"));
        }
    }
    Ok(())
}

fn usable(item: &ItemDef, class: &ClassDef) -> bool {
    (item.armor_type == ArmorType::None || class.armor_proficiency.contains(&item.armor_type))
        && item
            .weapon_type
            .is_none_or(|weapon| class.weapon_proficiency.contains(&weapon))
        && item
            .class_mask
            .as_ref()
            .is_none_or(|mask| mask.contains(&class.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    // [ARCH-064] The index names every file the loader reads, and loading only those gives the hash
    // it records, so a page that fetches the list loads what native loads.
    #[test]
    fn the_index_lists_what_loads_to_its_hash() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/base");
        let files = fetched_files(&dir).expect("the pack");
        assert!(files.iter().any(|file| file == "pack.json"));
        assert!(files.iter().any(|file| file.ends_with("/path.json")));
        assert!(!files.iter().any(|file| file.starts_with(NOT_FETCHED)));
        assert!(
            files.iter().all(|file| file.ends_with(".json")),
            "{files:?}"
        );
        let bytes: Vec<(String, Vec<u8>)> = files
            .iter()
            .map(|file| (file.clone(), std::fs::read(dir.join(file)).expect("a file")))
            .collect();
        let borrowed: Vec<(&str, &[u8])> = bytes
            .iter()
            .map(|(name, data)| (name.as_str(), data.as_slice()))
            .collect();
        let fetched = idle_content::load_bytes(&borrowed).expect("loads");
        let native = idle_content::load_dir(&dir).expect("loads");
        assert_eq!(fetched.content_hash(), native.content_hash());
        let text = index_json(&native.content_hash().to_hex(), &files).expect("json");
        let back: serde_json::Value = serde_json::from_str(&text).expect("parses");
        assert_eq!(back["files"].as_array().map(Vec::len), Some(files.len()));
        assert_eq!(back["content_hash"], native.content_hash().to_hex());
    }
}
