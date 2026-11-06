//! An export as a file, and a file read back (spec 11 §3.4): a page downloads a Blob and opens the
//! browser's file picker (`super::page`). Native has no save dialog without a new crate, so it writes
//! to the Downloads folder (else `exports/` beside the saves) and offers the export files found there
//! to import. A headless run holds the files in memory, as it holds the clipboard.

use std::path::{Path, PathBuf};

use bevy::prelude::Resource;

/// The prefix every export file's name starts with, which native's list of files to import looks for.
pub const FILE_PREFIX: &str = "wdi-save-";

/// Where export files go and come from.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub enum Files {
    /// A native folder.
    Folder(PathBuf),
    /// A page: downloads and the file picker.
    Page,
    /// In memory, `(name, text)` oldest first.
    Held(Vec<(String, String)>),
    /// Nowhere: copying is the only way out.
    Unavailable(String),
}

/// What [`Files::pick`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    /// The browser's picker is open; the file's text arrives in `super::inbox`.
    Later,
    /// The files to choose from, newest first.
    Listed(Vec<String>),
}

impl Files {
    /// The right one for how the app was started.
    pub fn for_run(headless: bool) -> Self {
        if headless {
            return Self::Held(Vec::new());
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self::Page
        }
        #[cfg(not(target_arch = "wasm32"))]
        match export_dir() {
            Some(dir) => Self::Folder(dir),
            None => Self::Unavailable("no Downloads or data folder in the environment".to_owned()),
        }
    }

    /// Saves `text` as `name`, and says where it went.
    pub fn offer(&mut self, name: &str, text: &str) -> Result<String, String> {
        match self {
            Self::Folder(dir) => write_file(dir, name, text),
            Self::Page => {
                super::page::download(name, text)?;
                Ok(format!("downloaded as {name}"))
            }
            Self::Held(held) => {
                held.retain(|(kept, _)| kept != name);
                held.push((name.to_owned(), text.to_owned()));
                Ok(format!("kept as {name}"))
            }
            Self::Unavailable(why) => Err(why.clone()),
        }
    }

    /// Opens the page's picker, or lists the export files there are to choose from.
    pub fn pick(&self) -> Result<Picked, String> {
        match self {
            Self::Folder(dir) => list_dir(dir).map(Picked::Listed),
            Self::Page => super::page::pick_file().map(|()| Picked::Later),
            Self::Held(held) => Ok(Picked::Listed(
                held.iter().rev().map(|(name, _)| name.clone()).collect(),
            )),
            Self::Unavailable(why) => Err(why.clone()),
        }
    }

    /// One of [`Picked::Listed`]'s files.
    pub fn read(&self, name: &str) -> Result<String, String> {
        match self {
            Self::Folder(dir) => read_file(dir, name),
            Self::Held(held) => held
                .iter()
                .find(|(kept, _)| kept == name)
                .map(|(_, text)| text.clone())
                .ok_or_else(|| format!("{name} is gone")),
            Self::Page | Self::Unavailable(_) => Err(format!("{name} cannot be read here")),
        }
    }

    /// Where native files go, for the screen to say.
    pub fn place(&self) -> Option<String> {
        match self {
            Self::Folder(dir) => Some(dir.display().to_string()),
            _ => None,
        }
    }
}

/// `wdi-save-<guild>-<yyyymmdd>.txt` (spec 11 §3.4), the guild's name kept to letters, numbers and
/// dashes so it is a file name on every system.
pub fn file_name(guild: &str, unix: i64) -> String {
    let mut kept = String::new();
    for c in guild.chars() {
        if c.is_alphanumeric() {
            kept.extend(c.to_lowercase());
        } else if !kept.is_empty() && !kept.ends_with('-') {
            kept.push('-');
        }
    }
    let kept = kept.trim_end_matches('-');
    let guild = if kept.is_empty() { "guild" } else { kept };
    format!("{FILE_PREFIX}{guild}-{}.txt", yyyymmdd(unix))
}

/// The UTC date of `unix` as `yyyymmdd`: days to the civil calendar by Howard Hinnant's algorithm.
pub fn yyyymmdd(unix: i64) -> String {
    let z = unix.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}")
}

/// The Downloads folder, if there is one, else `exports/` beside the saves' folder.
#[cfg(not(target_arch = "wasm32"))]
fn export_dir() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|home| home.is_absolute());
    if let Some(downloads) = home.map(|home| home.join("Downloads"))
        && downloads.is_dir()
    {
        return Some(downloads);
    }
    crate::saves::NativeSaveStore::platform()
        .and_then(|store| store.dir().parent().map(|dir| dir.join("exports")))
}

/// A name with no folder in it, so a listed name cannot reach outside its folder.
fn plain(name: &str) -> Result<&str, String> {
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        Err(format!("{name:?} is not a file name"))
    } else {
        Ok(name)
    }
}

fn write_file(dir: &Path, name: &str, text: &str) -> Result<String, String> {
    let path = dir.join(plain(name)?);
    std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    std::fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(format!("saved as {}", path.display()))
}

fn read_file(dir: &Path, name: &str) -> Result<String, String> {
    let path = dir.join(plain(name)?);
    std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))
}

/// The export files in `dir`, newest first.
fn list_dir(dir: &Path) -> Result<Vec<String>, String> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", dir.display())),
    };
    let mut found: Vec<(std::time::SystemTime, String)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let ours = name.starts_with(FILE_PREFIX)
                && Path::new(&name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"));
            let modified = entry.metadata().ok()?.modified().ok()?;
            ours.then_some((modified, name))
        })
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    Ok(found.into_iter().map(|(_, name)| name).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_reads_as_the_calendar_does() {
        assert_eq!(yyyymmdd(0), "19700101");
        assert_eq!(yyyymmdd(1_761_868_800), "20251031");
        assert_eq!(yyyymmdd(951_782_400), "20000229");
        assert_eq!(yyyymmdd(-1), "19691231");
    }

    // Spec 11 §3.4's name, safe on every system.
    #[test]
    fn a_file_is_named_for_its_guild_and_day() {
        assert_eq!(
            file_name("The Iron Keep", 1_761_868_800),
            "wdi-save-the-iron-keep-20251031.txt"
        );
        assert_eq!(file_name("../..", 0), "wdi-save-guild-19700101.txt");
        assert_eq!(file_name("", 0), "wdi-save-guild-19700101.txt");
    }

    // A folder: written, listed newest first, read back; a name with a folder in it is refused.
    #[test]
    fn a_folder_keeps_export_files() {
        let dir = std::env::temp_dir().join(format!("idle-app-exports-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut files = Files::Folder(dir.clone());
        assert_eq!(
            files.pick(),
            Ok(Picked::Listed(Vec::new())),
            "no folder yet"
        );
        files.offer("wdi-save-a-1.txt", "WDI1:a").expect("a");
        std::fs::write(dir.join("notes.txt"), "not ours").expect("another file");
        assert_eq!(
            files.pick(),
            Ok(Picked::Listed(vec!["wdi-save-a-1.txt".to_owned()]))
        );
        assert_eq!(files.read("wdi-save-a-1.txt"), Ok("WDI1:a".to_owned()));
        assert!(files.read("../wdi-save-a-1.txt").is_err());
        assert!(files.offer("../x.txt", "x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn held_files_list_newest_first() {
        let mut files = Files::for_run(true);
        files.offer("a", "1").expect("a");
        files.offer("b", "2").expect("b");
        files.offer("a", "3").expect("a again");
        assert_eq!(
            files.pick(),
            Ok(Picked::Listed(vec!["a".to_owned(), "b".to_owned()]))
        );
        assert_eq!(files.read("a"), Ok("3".to_owned()));
    }
}
