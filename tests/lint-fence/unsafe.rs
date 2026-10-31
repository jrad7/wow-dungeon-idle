// expect: usage of an `unsafe` block
pub fn probe(x: &u32) -> u32 {
    unsafe { *(x as *const u32) }
}
