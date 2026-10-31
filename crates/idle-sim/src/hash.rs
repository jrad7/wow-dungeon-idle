//! Determinism hashes: spec 03 §9, spec 12 §3.3. Tags: TEST-020, SIM-070.
//!
//! blake3 over canonical JSON: serde to a `serde_json::Value` (whose maps
//! sort their keys, since the workspace never enables `preserve_order`),
//! then to compact bytes. Derived `#[serde(skip)]` fields stay out.

use std::fmt;

use serde::Serialize;

use crate::events::Event;

/// A blake3 digest, shown as `blake3:<64 hex>` like the golden files.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest(pub [u8; 32]);

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("blake3:")?;
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Digest({self})")
    }
}

/// The canonical bytes of `value`: sorted keys, no whitespace.
pub fn canonical_json<T: Serialize>(value: &T) -> Vec<u8> {
    // Only a map with non-string keys can fail here, and no sim type has
    // one; the hash tests would catch a new one.
    let tree = serde_json::to_value(value).expect("sim types serialize to JSON");
    serde_json::to_vec(&tree).expect("a JSON value serializes")
}

pub fn digest<T: Serialize>(value: &T) -> Digest {
    Digest(*blake3::hash(&canonical_json(value)).as_bytes())
}

/// `event_hash` of a replay: the digest of every event in order.
pub fn event_hash(events: &[Event]) -> Digest {
    digest(&events)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Serialize)]
    struct Ab {
        b: u8,
        a: u8,
    }

    // [TEST-020] canonical JSON sorts keys, so field order does not matter.
    #[test]
    fn canonical_json_sorts_keys() {
        assert_eq!(canonical_json(&Ab { b: 2, a: 1 }), br#"{"a":1,"b":2}"#);
        let map: BTreeMap<&str, u8> = [("a", 1), ("b", 2)].into();
        assert_eq!(digest(&Ab { b: 2, a: 1 }), digest(&map));
        assert!(digest(&map).to_string().starts_with("blake3:"));
        assert_eq!(digest(&map).to_string().len(), "blake3:".len() + 64);
    }
}
