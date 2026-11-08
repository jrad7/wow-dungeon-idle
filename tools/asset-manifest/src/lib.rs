//! The client files the browser build fetches: their list, derived from content (`derive.rs`), and
//! turning that list into a static `data/` export (spec 01 §4.7, `[ARCH-070]`, `[ARCH-002]`). `main.rs`
//! is the command line and `record.rs` a server that logs what a browser asks for, to check the
//! derivation against. The README says how they fit together.

pub mod derive;
pub mod record;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use benilla_formats::web::static_name;

/// The file the engine reads for the name list (`Chain::index`).
pub const INDEX_FILE: &str = "__index";
/// The names the page fetches under its loader's bar before the game starts, the same JSON as the
/// index (`web/boot.js`).
pub const PRELOAD_FILE: &str = "__preload";

/// The manifest's names, one a line in its one spelling; `#` starts a comment. A name that could
/// leave the export's folder is refused, since `export` writes to it.
pub fn parse_manifest(text: &str) -> Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        names.insert(checked_name(line)?);
    }
    Ok(names)
}

/// The manifest's text: a header, then the names in order, so a regeneration diffs cleanly.
pub fn render_manifest(header: &str, names: &BTreeSet<String>) -> String {
    let mut text = String::new();
    for line in header.lines() {
        text.push_str("# ");
        text.push_str(line);
        text.push('\n');
    }
    for name in names {
        text.push_str(name);
        text.push('\n');
    }
    text
}

/// `name` in its one spelling, if it stays under the data root.
pub fn checked_name(name: &str) -> Result<String> {
    let spelled = static_name(name);
    let path = Path::new(&spelled);
    let inside = path
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    if spelled.is_empty() || !inside || spelled == INDEX_FILE || spelled == PRELOAD_FILE {
        bail!("{name:?} is not a file under the data root");
    }
    Ok(spelled)
}

/// The name list as the engine reads it: a JSON array. It takes either separator and any case for a
/// lookup, but walks a listing by the client's own `\`, so that is what it gets.
pub fn render_index(names: &BTreeSet<String>) -> String {
    let client_names: Vec<String> = names.iter().map(|name| name.replace('/', "\\")).collect();
    serde_json::Value::from(client_names).to_string()
}

/// One manifest name's place in the client.
#[derive(Debug, PartialEq, Eq)]
pub struct ClientFile {
    pub name: String,
    /// `None`: the chain does not have it.
    pub bytes: Option<u64>,
}

/// What the client holds for each name. Listing every file reads each one, since the chain gives a
/// size only by way of its listfile, and not every file is in one.
pub fn sizes(chain: &benilla_formats::Chain, names: &BTreeSet<String>) -> Result<Vec<ClientFile>> {
    names
        .iter()
        .map(|name| {
            let bytes = if chain.contains(name) {
                let body = chain.read(name)?;
                Some(body.len() as u64)
            } else {
                None
            };
            Ok(ClientFile {
                name: name.clone(),
                bytes,
            })
        })
        .collect()
}

/// What an export wrote.
#[derive(Debug, PartialEq, Eq)]
pub struct Exported {
    pub files: usize,
    pub bytes: u64,
}

/// Writes each name's file under `out`, then the index and the preload list. A name the client lacks
/// fails the export rather than leaving a hole that shows up as a 404 in someone's browser, and so
/// does a preload name the export does not hold.
pub fn export(
    chain: &benilla_formats::Chain,
    names: &BTreeSet<String>,
    preload: &BTreeSet<String>,
    out: &Path,
) -> Result<Exported> {
    if let Some(stray) = preload.difference(names).next() {
        bail!("{stray}: in the preload list but not in the manifest");
    }
    let mut bytes = 0;
    for name in names {
        let body = chain
            .read(name)
            .with_context(|| format!("{name}: in the manifest but not readable in the client"))?;
        bytes += body.len() as u64;
        write_under(out, name, &body)?;
    }
    write_under(out, INDEX_FILE, render_index(names).as_bytes())?;
    write_under(out, PRELOAD_FILE, render_index(preload).as_bytes())?;
    Ok(Exported {
        files: names.len(),
        bytes,
    })
}

fn write_under(out: &Path, name: &str, body: &[u8]) -> Result<()> {
    let path: PathBuf = out.join(name);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    }
    fs::write(&path, body).with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // [ARCH-002] A manifest is names, and export must not write outside its folder.
    #[test]
    fn a_name_cannot_leave_the_data_root() {
        for bad in [
            "../secret",
            "world/../../x",
            "/etc/passwd",
            "__index",
            "__preload",
            "",
        ] {
            assert!(checked_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(checked_name(r"World\WMO\A.wmo").unwrap(), "world/wmo/a.wmo");
    }

    #[test]
    fn a_manifest_reads_back_what_it_wrote() {
        let names = parse_manifest("# note\n\nWorld\\A.wmo\nworld/a.wmo\nb.m2\n").unwrap();
        assert_eq!(names.len(), 2);
        let text = render_manifest("a header\nof two lines", &names);
        assert!(text.starts_with("# a header\n# of two lines\n"));
        assert_eq!(parse_manifest(&text).unwrap(), names);
    }

    // [ARCH-070] [PRES-091] The index is what stops a static server seeing a request for a missing
    // candidate, and the engine reading a name outside the list.
    #[test]
    fn the_index_is_a_json_array_of_client_names() {
        let names = parse_manifest("world/wmo/a.wmo\n").unwrap();
        assert_eq!(render_index(&names), r#"["world\\wmo\\a.wmo"]"#);
    }

    // [ARCH-002] [ARCH-070] The owner's client has every name in the committed list.
    #[test]
    #[ignore = "owner: reads the 1.12.1 client at IDLE_DATA"]
    fn the_client_has_every_name_in_the_manifest() {
        let data = std::env::var_os("IDLE_DATA").expect("IDLE_DATA names the client's Data folder");
        let chain = benilla_formats::Chain::open(Path::new(&data)).unwrap();
        let names = parse_manifest(include_str!("../files.txt")).unwrap();
        assert!(!names.is_empty());
        let missing: Vec<&String> = names.iter().filter(|n| !chain.contains(n)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
