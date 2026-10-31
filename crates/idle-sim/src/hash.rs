//! Determinism hashes: spec 03 §9, spec 12 §3.3. Tags: TEST-020, SIM-070.
//!
//! blake3 over canonical JSON: serde to a `serde_json::Value`, then written
//! compactly with every object's keys sorted here, explicitly, so the bytes
//! do not depend on whether some crate in the build turns on serde_json's
//! `preserve_order` feature (Cargo unifies features per binary). Derived
//! `#[serde(skip)]` fields stay out.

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
    let mut out = Vec::new();
    write_sorted(&tree, &mut out);
    out
}

/// Compact JSON with object keys in byte order, whatever order the map
/// holds them in.
fn write_sorted(value: &serde_json::Value, out: &mut Vec<u8>) {
    use serde_json::Value;
    match value {
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_sorted(item, out);
            }
            out.push(b']');
        }
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_unstable_by(|a, b| a.0.cmp(b.0));
            out.push(b'{');
            for (i, (key, item)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_scalar(&Value::String(key.clone()), out);
                out.push(b':');
                write_sorted(item, out);
            }
            out.push(b'}');
        }
        scalar => write_scalar(scalar, out),
    }
}

fn write_scalar(value: &serde_json::Value, out: &mut Vec<u8>) {
    serde_json::to_writer(out, value).expect("a JSON scalar serializes");
}

pub fn digest<T: Serialize>(value: &T) -> Digest {
    Digest(*blake3::hash(&canonical_json(value)).as_bytes())
}

/// `event_hash` of a replay: the digest of every event in order.
pub fn event_hash(events: &[Event]) -> Digest {
    digest(&events)
}

/// [`event_hash`] one event at a time, without keeping them: the same
/// bytes (`[`, the events' canonical JSON joined by `,`, `]`), the same
/// digest.
#[derive(Default)]
pub struct EventHasher {
    hasher: blake3::Hasher,
    count: usize,
}

impl EventHasher {
    pub fn add(&mut self, event: &Event) {
        self.hasher
            .update(if self.count == 0 { b"[" } else { b"," });
        self.hasher.update(&canonical_json(event));
        self.count += 1;
    }

    pub fn finish(mut self) -> Digest {
        if self.count == 0 {
            self.hasher.update(b"[");
        }
        self.hasher.update(b"]");
        Digest(*self.hasher.finalize().as_bytes())
    }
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

    /// Serializes as a map with its keys in the order given, like a
    /// `preserve_order` map would.
    struct Ordered(Vec<(&'static str, serde_json::Value)>);

    impl Serialize for Ordered {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            use serde::ser::SerializeMap;
            let mut map = s.serialize_map(Some(self.0.len()))?;
            for (k, v) in &self.0 {
                map.serialize_entry(k, v)?;
            }
            map.end()
        }
    }

    // [TEST-020] the digest sorts keys itself, at every depth: a map that
    // keeps insertion order (serde_json `preserve_order`) hashes the same.
    #[test]
    fn digest_sorts_keys_of_an_ordered_map() {
        let inner = serde_json::json!({ "y": 2, "x": [1, { "q": 1, "p": "s" }] });
        let shuffled = Ordered(vec![("b", inner.clone()), ("a", serde_json::json!(null))]);
        assert_eq!(
            canonical_json(&shuffled),
            br#"{"a":null,"b":{"x":[1,{"p":"s","q":1}],"y":2}}"#
        );
        let sorted = Ordered(vec![("a", serde_json::json!(null)), ("b", inner)]);
        assert_eq!(digest(&shuffled), digest(&sorted));
    }
}
