// expect: use of a disallowed method
pub fn probe() -> usize {
    std::env::args().count()
}
