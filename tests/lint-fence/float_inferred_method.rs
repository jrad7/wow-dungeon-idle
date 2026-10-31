// expect: float literal `2.0`
// [ARCH-060] A float method on an untyped float. rustc rejects `.sqrt()` on
// an ambiguous `{float}` (E0689), so in compiling code the type must be
// pinned by a written f32/f64 (disallowed_types, lint-repo) or come from a
// literal like this one; the float-literal scan fails it either way.
pub fn probe(n: u32) -> u32 {
    let x = 2.0;
    if x.sqrt() > 1.0 { n } else { 0 }
}
