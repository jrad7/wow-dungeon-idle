// expect: clean
// Control: integer bp math with BTreeMap passes the fence.
pub fn probe(base: i64, rate_bp: i64) -> i64 {
    let mut m = std::collections::BTreeMap::new();
    m.insert(1_u32, base * rate_bp / 10_000);
    m.values().sum()
}
