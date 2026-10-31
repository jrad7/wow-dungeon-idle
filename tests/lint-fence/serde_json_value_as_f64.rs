// expect: serde_json::Value::as_f64
// deps: serde_json
// [ARCH-060] Backlog 1.0.5: a float from a dependency's API, never named or
// written as a literal, so neither disallowed_types nor the scan sees it.
pub fn probe(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    a.as_f64() > b.as_f64()
}
