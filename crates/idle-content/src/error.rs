//! Load and validation diagnostics: spec 09 §5 (`[CONTENT-020]`,
//! `[CONTENT-023]`).

use std::fmt;

/// The message of the warning for an aura nothing refers to (`[CONTENT-023]`), so a
/// report over [`crate::ContentDb::warnings`] can pick those out.
pub const AURA_UNUSED: &str = "aura is not used by anything";

/// Errors fail the load; warnings fail it only under `--strict`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
}

/// One problem in a content pack, located by file, item id, and field
/// (`[CONTENT-020]`). A warning is a `ContentError` with
/// [`Severity::Warning`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ContentError {
    pub severity: Severity,
    /// The file, relative to its pack root and prefixed with the pack
    /// directory name when known (`base/abilities/warrior.json`).
    pub file: String,
    /// The item's id, when the problem belongs to one item.
    pub id: Option<String>,
    /// A path inside the item (`effects[0].damage.school`), when known.
    pub field: Option<String>,
    pub message: String,
    /// The `validate.rs`/`load.rs` line that raised it, for the
    /// validator-coverage test (task 1.1.8). Test builds only.
    #[cfg(test)]
    pub(crate) site: (&'static str, u32),
}

impl ContentError {
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl fmt::Display for ContentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{level}: {}", self.file)?;
        if let Some(id) = &self.id {
            write!(f, ": {id}")?;
        }
        if let Some(field) = &self.field {
            write!(f, ": {field}")?;
        }
        write!(f, ": {}", self.message)
    }
}

/// Collects diagnostics while a pack loads.
#[derive(Default, Debug)]
pub(crate) struct Diagnostics {
    pub(crate) list: Vec<ContentError>,
}

impl Diagnostics {
    #[cfg_attr(test, track_caller)]
    pub(crate) fn push(
        &mut self,
        severity: Severity,
        file: &str,
        id: Option<&str>,
        field: Option<String>,
        message: impl Into<String>,
    ) {
        self.list.push(ContentError {
            severity,
            file: file.to_owned(),
            id: id.map(str::to_owned),
            field,
            message: message.into(),
            #[cfg(test)]
            site: {
                let at = std::panic::Location::caller();
                (at.file(), at.line())
            },
        });
    }
}
