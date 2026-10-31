// expect: serde_json::Number::from_f64
// deps: serde_json
pub fn probe(a: &serde_json::Value) -> Option<serde_json::Number> {
    serde_json::Number::from_f64(a.as_f64()?)
}
