// expect: serde_json::Value::is_f64
// deps: serde_json
pub fn probe(a: &serde_json::Value) -> bool {
    a.is_f64()
}
