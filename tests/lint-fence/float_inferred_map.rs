// expect: float literal `0.5`
// [ARCH-060] BTreeMap<u32, f64> inferred from an untyped literal.
pub fn probe() -> usize {
    let mut m = std::collections::BTreeMap::new();
    m.insert(1_u32, 0.5);
    m.len()
}
