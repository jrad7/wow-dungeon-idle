//! Export and import text, and the cheap slot peek: spec 11 §3.4, §3.2.
//! Tags: SAVE-030, SAVE-031, SAVE-070.
//!
//! An export is one line, `WDI1:` + base64(gzip(compact save JSON))
//! (`[SAVE-030]`). [`import`] accepts exactly that and nothing else: it
//! trims, checks the magic, decodes, gunzips at most `export_max_bytes`
//! (`tuning:save`), then runs the whole load (migrate, deserialize,
//! reconcile) so the caller can show an [`ImportPreview`] before any slot
//! is written (`[SAVE-031]`). Writing the slot is the app's (§3.2); the
//! sim never touches storage (`[SAVE-010]`).
//!
//! Pure: no I/O, no clock. gzip's header time is fixed at 0, so the same
//! save always exports to the same text.

use std::io::{Read, Write};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::bufread::GzDecoder;
use flate2::write::GzEncoder;
use idle_content::ContentDb;
use serde::Deserialize;

use super::{LoadError, LoadOutcome, LoadWarning, SaveSummary, Style, decode, encode};
use crate::Game;

/// The export envelope's magic, version 1 (spec 11 §3.4). Independent of
/// `format_version`, which the JSON inside carries; a later envelope
/// (`WDI2:`) gets its own magic (spec 11 §6).
pub const EXPORT_MAGIC: &str = "WDI1:";

/// Why an import was refused (spec 11 §4). Nothing is written on any of
/// them.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ImportError {
    /// The text does not start with [`EXPORT_MAGIC`].
    #[error("not a save export (it must start with `{EXPORT_MAGIC}`)")]
    BadMagic,
    /// The text after the magic is not standard base64.
    #[error("the export text is damaged (bad base64): {0}")]
    Base64(String),
    /// The decoded bytes are not exactly one complete gzip stream.
    #[error("the export text is damaged (bad gzip): {0}")]
    Gzip(String),
    /// The save inside is larger than `tuning:save.export_max_bytes`.
    #[error("the save inside is larger than {limit} bytes")]
    TooLarge { limit: u32 },
    /// The save inside did not load (§3.5, §3.6).
    #[error(transparent)]
    Load(#[from] LoadError),
}

/// An import that loaded, before anything is written (`[SAVE-031]`).
pub struct Imported {
    /// The save JSON as exported: what the app writes to the slot the
    /// player picks. Loading it again migrates and reconciles again.
    pub bytes: Vec<u8>,
    /// The loaded game, for "load it now" after the slot is written.
    pub outcome: LoadOutcome,
}

/// What the import screen shows before the player confirms (spec 11 §3.4
/// step 5): guild name, level, hero count, last seen, warnings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportPreview {
    pub summary: SaveSummary,
    pub last_seen_unix: i64,
    /// The save's version when it was older than this build's.
    pub migrated_from: Option<u32>,
    pub warnings: Vec<LoadWarning>,
}

impl Imported {
    /// The preview of this import. Its summary is the loaded game's (after
    /// migration and reconciliation), not the one stored in the file,
    /// which a hand edit or a reconciled run can leave stale.
    pub fn preview(&self) -> ImportPreview {
        ImportPreview {
            summary: SaveSummary::of(self.outcome.game.state()),
            last_seen_unix: self.outcome.last_seen_unix,
            migrated_from: self.outcome.migrated_from,
            warnings: self.outcome.warnings.clone(),
        }
    }
}

/// The export text of `game` (the current state, not a slot), saved at
/// `last_seen_unix` (`[SAVE-030]`).
pub fn export(game: &Game, created_unix: i64, last_seen_unix: i64) -> String {
    wrap(&encode(game, created_unix, last_seen_unix, Style::Compact))
}

/// The export text of a slot's bytes (spec 11 §3.4 "of any slot"). JSON
/// has its insignificant whitespace dropped (a pretty manual save exports
/// like the game) and nothing else changed, so a slot that parses but does
/// not load keeps every value for a hand repair; bytes that are not JSON
/// (a corrupt slot) are exported as they are. Either way the player can
/// always get them out (`[SAVE-070]`, §3.8); a broken one fails on import
/// with [`LoadError::BadJson`].
pub fn export_bytes(bytes: &[u8]) -> String {
    if serde_json::from_slice::<serde::de::IgnoredAny>(bytes).is_ok() {
        wrap(&compact(bytes))
    } else {
        wrap(bytes)
    }
}

/// Valid JSON `bytes` without the whitespace outside strings: serde_json's
/// compact form of the same text, every token kept byte for byte.
fn compact(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let (mut in_string, mut escaped) = (false, false);
    for &b in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
        } else if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
            continue;
        } else if b == b'"' {
            in_string = true;
        }
        out.push(b);
    }
    out
}

/// `WDI1:` + base64(gzip(`json`)), the bytes as they are.
pub(super) fn wrap(json: &[u8]) -> String {
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(json).expect("writing to a Vec never fails");
    let zipped = gz.finish().expect("writing to a Vec never fails");
    let mut text = String::from(EXPORT_MAGIC);
    STANDARD.encode_string(zipped, &mut text);
    text
}

/// The save JSON inside an export text, at most `max_bytes` long, without
/// loading it (spec 11 §3.4 steps 1–2).
pub fn unwrap(text: &str, max_bytes: u32) -> Result<Vec<u8>, ImportError> {
    let body = text
        .trim()
        .strip_prefix(EXPORT_MAGIC)
        .ok_or(ImportError::BadMagic)?;
    let zipped = STANDARD
        .decode(body)
        .map_err(|e| ImportError::Base64(e.to_string()))?;
    let mut json = Vec::new();
    let mut gz = GzDecoder::new(zipped.as_slice());
    // One byte past the limit tells "exactly at the limit" from "over it"
    // without inflating the rest of a gzip bomb.
    (&mut gz)
        .take(u64::from(max_bytes).saturating_add(1))
        .read_to_end(&mut json)
        .map_err(|e| ImportError::Gzip(e.to_string()))?;
    if u64::try_from(json.len()).unwrap_or(u64::MAX) > u64::from(max_bytes) {
        return Err(ImportError::TooLarge { limit: max_bytes });
    }
    // Exactly one gzip stream: bytes after it (garbage, a second member)
    // are not part of the export and are refused, not dropped.
    if !gz.into_inner().is_empty() {
        return Err(ImportError::Gzip("bytes after the gzip stream".to_owned()));
    }
    Ok(json)
}

/// Reads an export text and loads the save inside against `content`
/// (spec 11 §3.4): magic, base64, gunzip under
/// `tuning:save.export_max_bytes`, then [`decode`] (migrate, deserialize,
/// reconcile). Writes nothing; the caller shows [`Imported::preview`] and
/// writes [`Imported::bytes`] on confirm (`[SAVE-031]`).
pub fn import(content: Arc<ContentDb>, text: &str) -> Result<Imported, ImportError> {
    let bytes = unwrap(text, content.tuning().save.export_max_bytes)?;
    let outcome = decode(content, &bytes)?;
    Ok(Imported { bytes, outcome })
}

/// A slot's description without loading its game (spec 11 §3.2): the
/// envelope and `summary` only. The app pairs it with the slot it read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotInfo {
    /// The stored bytes' length.
    pub size: usize,
    /// May be newer than this build's; loading such a save fails
    /// (`[SAVE-003]`), but it still lists.
    pub format_version: u32,
    pub created_unix: i64,
    pub last_seen_unix: i64,
    pub summary: SaveSummary,
}

/// The envelope fields [`peek`] reads. Every other field, `game` included,
/// is skipped by serde (`IgnoredAny`) without being built.
#[derive(Deserialize)]
struct Envelope {
    format_version: u64,
    created_unix: i64,
    last_seen_unix: i64,
    summary: SaveSummary,
}

/// The cheap slot listing read (spec 11 §3.2): parses the envelope and
/// `summary` and skips `game`. Fails with [`LoadError::BadJson`] when the
/// bytes are not a save; a corrupt slot is still exportable
/// ([`export_bytes`]).
pub fn peek(bytes: &[u8]) -> Result<SlotInfo, LoadError> {
    let env: Envelope =
        serde_json::from_slice(bytes).map_err(|e| LoadError::BadJson(e.to_string()))?;
    if env.format_version == 0 {
        return Err(LoadError::BadJson("no format_version".to_owned()));
    }
    Ok(SlotInfo {
        size: bytes.len(),
        format_version: u32::try_from(env.format_version).unwrap_or(u32::MAX),
        created_unix: env.created_unix,
        last_seen_unix: env.last_seen_unix,
        summary: env.summary,
    })
}
