//! Spec 11 §8 export/import tests (task 1.8.3): the round trip, each
//! `ImportError`, the preview, and the slot peek.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::tests::populated;
use super::*;
use crate::tests::content;

/// Base64 of the gzip of `json`, behind the magic: an export of anything.
fn wrapped(json: &[u8]) -> String {
    export_bytes(json)
}

// Done (1.8.3): [SAVE-030] export(import(export(x))) == export(x), for the
// game itself and for the imported bytes; the text is one line with the
// magic, and the imported game is the exported one.
#[test]
fn export_import_export_is_stable() {
    let game = populated(21, 30);
    let text = export(&game, 100, 200);
    assert!(text.starts_with(EXPORT_MAGIC));
    assert!(!text.contains(char::is_whitespace), "one line");
    assert_eq!(export(&game, 100, 200), text, "deterministic");

    let imported = import(content(), &text).expect("imports");
    assert_eq!(export_bytes(&imported.bytes), text);
    assert_eq!(export(&imported.outcome.game, 100, 200), text);
    assert_eq!(imported.outcome.game.state(), game.state());
    assert_eq!(imported.bytes, encode(&game, 100, 200, Style::Compact));

    // Surrounding whitespace (a paste, a file's newline) is trimmed.
    let padded = format!("  \n{text}\r\n");
    assert_eq!(
        export_bytes(&import(content(), &padded).unwrap().bytes),
        text
    );
}

// [SAVE-030] Exporting a slot compacts it: a pretty manual save exports
// to the same text as the game. Bytes that are not JSON still export
// ([SAVE-070]) and fail on import as a load error, not a format one.
#[test]
fn a_slot_exports_compact_and_a_corrupt_one_still_exports() {
    let game = populated(22, 5);
    let pretty = encode(&game, 1, 2, Style::Pretty);
    assert_eq!(export_bytes(&pretty), export(&game, 1, 2));

    let corrupt = b"{\"format_version\": 5, \"game\": {tru";
    let text = export_bytes(corrupt);
    assert_eq!(unwrap(&text, 1 << 20).unwrap(), corrupt);
    assert!(matches!(
        import(content(), &text),
        Err(ImportError::Load(LoadError::BadJson(_)))
    ));
}

// [SAVE-030] Anything without the `WDI1:` magic is `BadMagic`: no prefix,
// another version's magic, lowercase, a bare save JSON.
#[test]
fn a_bad_magic_is_refused() {
    let text = export(&populated(23, 0), 0, 0);
    let body = text.strip_prefix(EXPORT_MAGIC).unwrap();
    for bad in [
        body.to_owned(),
        format!("WDI2:{body}"),
        format!("wdi1:{body}"),
        format!("XWDI1:{body}"),
        String::new(),
        "{\"format_version\": 5}".to_owned(),
    ] {
        assert!(
            matches!(import(content(), &bad), Err(ImportError::BadMagic)),
            "{bad:.20}"
        );
    }
}

// [SAVE-030] Truncated or damaged base64 is `Base64`; base64 that decodes
// to a cut-off gzip stream, or to bytes that are not gzip, is `Gzip`.
#[test]
fn damaged_text_gives_base64_and_gzip_errors() {
    let text = export(&populated(24, 0), 0, 0);
    // Cut off mid-quad: not valid base64.
    let cut = &text[..text.len() - 1];
    assert!(matches!(
        import(content(), cut),
        Err(ImportError::Base64(_))
    ));
    let mut star = text.clone();
    star.insert(EXPORT_MAGIC.len() + 4, '*');
    assert!(matches!(
        import(content(), &star),
        Err(ImportError::Base64(_))
    ));
    // Cut off on a quad boundary: valid base64 of half a gzip stream.
    let zipped = STANDARD.decode(&text[EXPORT_MAGIC.len()..]).unwrap();
    let half = format!(
        "{EXPORT_MAGIC}{}",
        STANDARD.encode(&zipped[..zipped.len() / 2])
    );
    assert!(matches!(
        import(content(), &half),
        Err(ImportError::Gzip(_))
    ));
    // Base64 of plain JSON, not gzipped.
    let plain = format!("{EXPORT_MAGIC}{}", STANDARD.encode(b"{\"a\": 1}"));
    assert!(matches!(
        import(content(), &plain),
        Err(ImportError::Gzip(_))
    ));
}

// [SAVE-030] A save larger than `tuning:save.export_max_bytes` once
// inflated is `TooLarge`, even when its text is small (gzip of padding);
// one at exactly the limit is not.
#[test]
fn an_oversize_payload_is_too_large() {
    let limit = content().tuning().save.export_max_bytes;
    let size = usize::try_from(limit).unwrap();
    // JSON whitespace pads the save to the limit, then one byte past it.
    let mut json = encode(&populated(25, 0), 0, 0, Style::Compact);
    json.resize(size + 1, b' ');
    let text = super::export::wrap(&json);
    assert!(text.len() < size / 100, "the text itself is small");
    assert_eq!(
        import(content(), &text).err(),
        Some(ImportError::TooLarge { limit })
    );
    json.truncate(size);
    let at_limit = super::export::wrap(&json);
    assert!(import(content(), &at_limit).is_ok());

    // The same cut directly, on a small limit.
    let small = wrapped(b"[1, 2, 3]");
    assert_eq!(unwrap(&small, 7).unwrap(), b"[1,2,3]");
    assert_eq!(unwrap(&small, 6), Err(ImportError::TooLarge { limit: 6 }));
}

// [SAVE-031] [SAVE-003] Import loads the whole save before anything is
// written: an old save is migrated and its preview says from which
// version; unknown ids show as warnings; a save from a newer build is a
// load error.
#[test]
fn import_migrates_reconciles_and_previews() {
    let game = populated(26, 3);
    let mut v: Value = serde_json::from_slice(&encode(&game, 7, 9, Style::Compact)).unwrap();
    v["game"]["guild"]["bank"]["items"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "id": 9999, "def": "item:also_gone", "count": 1,
            "obtained": [1, 5], "bound_to": null
        }));
    let text = wrapped(&serde_json::to_vec(&v).unwrap());
    let preview = import(content(), &text).unwrap().preview();
    assert_eq!(preview.summary.hero_count, 1);
    assert!(!preview.summary.guild_name.is_empty());
    assert_eq!(preview.last_seen_unix, 9);
    assert_eq!(preview.migrated_from, None);
    assert_eq!(
        preview.warnings,
        vec![LoadWarning::ItemQuarantined {
            item: crate::state::ItemInstanceId(9999),
            def: "item:also_gone".into(),
            unequipped_from: None,
        }]
    );

    let v1 = include_bytes!("../../tests/saves/v1.json");
    let preview = import(content(), &wrapped(v1)).unwrap().preview();
    assert_eq!(preview.migrated_from, Some(1));

    v["format_version"] = json!(CURRENT_FORMAT_VERSION + 1);
    let future = wrapped(&serde_json::to_vec(&v).unwrap());
    assert!(matches!(
        import(content(), &future),
        Err(ImportError::Load(LoadError::FromTheFuture { .. }))
    ));
}

// spec 11 §3.2: `peek` reads the envelope and summary of any slot, the
// fixtures of every format included, and of a save too new to load.
#[test]
fn peek_reads_the_envelope_only() {
    let game = populated(27, 3);
    let bytes = encode(&game, 5, 6, Style::Pretty);
    let info = peek(&bytes).unwrap();
    let file = SaveFile::of(&game, 5, 6);
    assert_eq!(
        info,
        SlotInfo {
            size: bytes.len(),
            format_version: CURRENT_FORMAT_VERSION,
            created_unix: 5,
            last_seen_unix: 6,
            summary: file.summary,
        }
    );

    for (version, fixture) in [
        (1, &include_bytes!("../../tests/saves/v1.json")[..]),
        (5, &include_bytes!("../../tests/saves/v5.json")[..]),
    ] {
        let info = peek(fixture).unwrap();
        assert_eq!(info.format_version, version);
        assert_eq!(info.summary.hero_count, 1);
    }

    // `game` is never read: a save whose game is not a game still peeks.
    let mut v: Value = serde_json::from_slice(&bytes).unwrap();
    v["game"] = json!("not a game");
    v["format_version"] = json!(99);
    let info = peek(&serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(info.format_version, 99);

    assert!(matches!(peek(b"not json"), Err(LoadError::BadJson(_))));
    v["format_version"] = json!(0);
    assert!(matches!(
        peek(&serde_json::to_vec(&v).unwrap()),
        Err(LoadError::BadJson(_))
    ));
}

// [SAVE-030] Import accepts exactly one gzip stream: bytes after it (a
// second gzip member, garbage) are `Gzip`, not silently dropped.
#[test]
fn bytes_after_the_gzip_stream_are_refused() {
    let text = export(&populated(28, 0), 0, 0);
    let zipped = STANDARD.decode(&text[EXPORT_MAGIC.len()..]).unwrap();
    let second = STANDARD
        .decode(&wrapped(b"{\"a\":1}")[EXPORT_MAGIC.len()..])
        .unwrap();
    for tail in [&b"garbage"[..], &second[..]] {
        let mut bytes = zipped.clone();
        bytes.extend_from_slice(tail);
        let bad = format!("{EXPORT_MAGIC}{}", STANDARD.encode(&bytes));
        assert!(
            matches!(import(content(), &bad), Err(ImportError::Gzip(_))),
            "{:?}",
            import(content(), &bad).err()
        );
    }
}

// [SAVE-031] The preview describes the game the import loads (after
// migration and reconciliation), not the summary written in the file: a
// hand-edited summary does not show.
#[test]
fn the_preview_reads_the_loaded_game_not_the_stored_summary() {
    let game = populated(29, 3);
    let mut v: Value = serde_json::from_slice(&encode(&game, 1, 2, Style::Compact)).unwrap();
    v["summary"]["hero_count"] = json!(42);
    v["summary"]["guild_name"] = json!("Liar");
    v["summary"]["in_run"] = json!(true);
    let preview = import(content(), &wrapped(&serde_json::to_vec(&v).unwrap()))
        .unwrap()
        .preview();
    assert_eq!(preview.summary, SaveFile::of(&game, 1, 2).summary);
}

// [SAVE-070] Exporting a slot only drops JSON whitespace: bytes that parse
// as JSON but would not survive a `Value` round trip (an integer past u64,
// a repeated key) export unchanged, so they can be repaired by hand.
#[test]
fn exporting_a_slot_never_rewrites_its_values() {
    for raw in [
        &b"{\"format_version\":5,\"x\":18446744073709551616}"[..],
        &b"{\"b\":1,\"a\":2,\"a\":3}"[..],
        &b"[\"a  b\\\" \\\\\",1.50]"[..],
    ] {
        assert_eq!(unwrap(&export_bytes(raw), 1 << 20).unwrap(), raw);
    }
    let spaced = b" { \"a\" :\n [ 1 , \"x y\" ] }\n";
    assert_eq!(
        unwrap(&export_bytes(spaced), 1 << 20).unwrap(),
        b"{\"a\":[1,\"x y\"]}"
    );
}
