// expect: use of a disallowed method `serde_json::Number::from_f64`
// deps: serde_json
// The argument also trips the `Value::as_f64` ban, whose snippet shows this
// source line, so the expectation names the clippy message, not the path.
pub fn probe(a: &serde_json::Value) -> Option<serde_json::Number> {
    serde_json::Number::from_f64(a.as_f64()?)
}
