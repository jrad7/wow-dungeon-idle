// expect: serde_json::Number::as_f64
// deps: serde_json
pub fn probe(a: &serde_json::Number, b: &serde_json::Number) -> bool {
    a.as_f64() > b.as_f64()
}
