// expect: clean
// deps: serde_json
// Control: reading JSON numbers as integers is allowed.
pub fn probe(a: &serde_json::Value, b: &serde_json::Number) -> bool {
    a.as_i64() > b.as_i64() && a.is_u64() && serde_json::Number::from(7u32).is_i64()
}
