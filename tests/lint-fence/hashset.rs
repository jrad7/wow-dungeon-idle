// expect: use of a disallowed type
pub fn probe() -> usize {
    let s: std::collections::HashSet<u32> = Default::default();
    s.len()
}
