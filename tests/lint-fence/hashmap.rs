// expect: use of a disallowed type
pub fn probe() -> usize {
    let m: std::collections::HashMap<u32, u32> = Default::default();
    m.len()
}
