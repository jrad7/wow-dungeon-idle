// expect: float literal `0.75`
// [ARCH-060] An untyped float compared, never added: no written type for
// disallowed_types, no `+ - * /` for float_arithmetic. The float-literal scan
// (crates/idle-sim/tests/float_fence.rs) catches it.
pub fn probe(n: i32) -> i32 {
    let r = 0.75;
    if r > 0.5 { n } else { 0 }
}
