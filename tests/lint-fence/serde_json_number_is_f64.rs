// expect: serde_json::Number::is_f64
// deps: serde_json
pub fn probe(a: &serde_json::Number) -> bool {
    a.is_f64()
}
